use crate::{DeclareError, LockError};
use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use std::hash::Hash;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::ThreadId;

#[cfg(test)]
mod tests;

enum Release {
    Declaration,
    Lock(usize),
}

#[derive(Debug)]
struct Entry<E> {
    // Slots belong to one reservation and never change while guards exist.
    reserved: HashMap<E, usize>,
    locked: HashSet<usize>,
    active: bool,
}

impl<E: Eq + Hash> Entry<E> {
    fn slot(&self, id: &E) -> Option<usize> {
        if !self.active {
            return None;
        }
        self.reserved.get(id).copied()
    }
}

#[derive(Debug)]
pub(crate) struct Core<E: Eq + Hash + Clone + Debug> {
    declared: Mutex<HashMap<ThreadId, Entry<E>>>,
    condvar: Condvar,
    #[cfg(test)]
    waiting: std::sync::OnceLock<std::sync::mpsc::Sender<ThreadId>>,
}

impl<E: Eq + Hash + Clone + Debug> Core<E> {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            declared: Mutex::new(HashMap::new()),
            condvar: Condvar::new(),
            #[cfg(test)]
            waiting: std::sync::OnceLock::new(),
        })
    }

    pub(crate) fn declare(
        self: &Arc<Self>,
        resources: &[E],
    ) -> Result<Reservation<E>, DeclareError> {
        let tid = std::thread::current().id();
        if self.declared.lock().unwrap().contains_key(&tid) {
            return Err(DeclareError::AlreadyDeclared);
        }

        // User-defined Clone runs outside the mutex and may itself declare IDs.
        let reserved: HashMap<_, _> = resources
            .iter()
            .cloned()
            .enumerate()
            .map(|(slot, id)| (id, slot))
            .collect();
        let mut declared = self.declared.lock().unwrap();
        if declared.contains_key(&tid) {
            return Err(DeclareError::AlreadyDeclared);
        }
        while reserved.keys().any(|id| {
            declared
                .values()
                .any(|entry| entry.reserved.contains_key(id))
        }) {
            #[cfg(test)]
            if let Some(waiting) = self.waiting.get() {
                // Notify under the declaration mutex so a release cannot race ahead of wait.
                let _ = waiting.send(tid);
            }
            declared = self.condvar.wait(declared).unwrap();
        }

        declared.insert(
            tid,
            Entry {
                reserved,
                locked: HashSet::new(),
                active: true,
            },
        );
        Ok(Reservation {
            core: self.clone(),
            _not_send_sync: std::marker::PhantomData,
        })
    }

    fn acquire(&self, id: &E) -> Result<LockedId<'_, E>, LockError> {
        let tid = std::thread::current().id();
        let mut declared = self.declared.lock().unwrap();
        let entry = declared.get_mut(&tid).ok_or(LockError::NotDeclared)?;
        let slot = entry.slot(id).ok_or(LockError::NotDeclared)?;
        if !entry.locked.insert(slot) {
            return Err(LockError::AlreadyLocked);
        }
        Ok(LockedId { core: self, slot })
    }

    fn release(&self, release: Release) {
        let tid = std::thread::current().id();
        // A user-defined Hash or Eq can panic during lookup. Cleanup only
        // needs the thread ID and slot and must not panic again on poison.
        let mut declared = self.declared.lock().unwrap_or_else(|err| err.into_inner());
        let entry = declared
            .get_mut(&tid)
            .expect("guard requires a reservation");
        match release {
            Release::Lock(slot) => {
                entry.locked.remove(&slot);
            }
            Release::Declaration => entry.active = false,
        }
        if !entry.active && entry.locked.is_empty() {
            let removed = declared.remove(&tid);
            drop(declared);
            self.condvar.notify_all();
            drop(removed);
        }
    }

    pub(crate) fn is_declared(&self, resource: &E) -> bool {
        let tid = std::thread::current().id();
        self.declared
            .lock()
            .unwrap()
            .get(&tid)
            .and_then(|entry| entry.slot(resource))
            .is_some()
    }
}

#[derive(Debug)]
pub(crate) struct Reservation<E: Eq + Hash + Clone + Debug> {
    core: Arc<Core<E>>,
    _not_send_sync: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl<E: Eq + Hash + Clone + Debug> Reservation<E> {
    pub(crate) fn is_declared(&self, resource: &E) -> bool {
        self.core.is_declared(resource)
    }
}

impl<E: Eq + Hash + Clone + Debug> Drop for Reservation<E> {
    fn drop(&mut self) {
        self.core.release(Release::Declaration);
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Resource<E: Eq + Hash + Clone + Debug, R> {
    core: Arc<Core<E>>,
    resource_type: E,
    resource: Arc<Mutex<R>>,
}

impl<E: Eq + Hash + Clone + Debug, R> Resource<E, R> {
    pub(crate) fn new(core: &Arc<Core<E>>, resource_type: E, resource: R) -> Self {
        Self {
            core: core.clone(),
            resource_type,
            resource: Arc::new(Mutex::new(resource)),
        }
    }

    pub(crate) fn belongs_to(&self, declaration: &Reservation<E>) -> bool {
        Arc::ptr_eq(&self.core, &declaration.core)
    }

    pub(crate) fn lock(&self) -> Result<Held<'_, E, R>, LockError> {
        let locked = self.core.acquire(&self.resource_type)?;
        let guard = self.resource.lock().map_err(|_| LockError::LockFailed)?;
        Ok(Held {
            guard,
            _locked: locked,
        })
    }
}

#[derive(Debug)]
struct LockedId<'a, E: Eq + Hash + Clone + Debug> {
    core: &'a Core<E>,
    slot: usize,
}

impl<E: Eq + Hash + Clone + Debug> Drop for LockedId<'_, E> {
    fn drop(&mut self) {
        self.core.release(Release::Lock(self.slot));
    }
}

#[derive(Debug)]
pub(crate) struct Held<'a, E: Eq + Hash + Clone + Debug, R> {
    // Drop the mutex guard before releasing the ID and waking waiters.
    guard: MutexGuard<'a, R>,
    _locked: LockedId<'a, E>,
}

impl<'a, E: Eq + Hash + Clone + Debug, R> Deref for Held<'a, E, R> {
    type Target = R;
    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

impl<'a, E: Eq + Hash + Clone + Debug, R> DerefMut for Held<'a, E, R> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.guard
    }
}

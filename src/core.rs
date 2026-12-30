use crate::{DeclareError, LockError};
use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use std::hash::Hash;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::ThreadId;

#[cfg(test)]
mod tests;

enum Release<'a, E> {
    Declaration,
    Lock(&'a E),
}

#[derive(Debug)]
struct Entry<E> {
    reserved: HashSet<E>,
    locked: HashSet<E>,
    active: bool,
}

impl<E: Eq + Hash> Entry<E> {
    fn is_declared(&self, id: &E) -> bool {
        self.active && self.reserved.contains(id)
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
        let mut declared = self.declared.lock().unwrap();
        if declared.contains_key(&tid) {
            return Err(DeclareError::AlreadyDeclared);
        }
        while resources
            .iter()
            .any(|id| declared.values().any(|entry| entry.reserved.contains(id)))
        {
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
                reserved: resources.iter().cloned().collect(),
                locked: HashSet::new(),
                active: true,
            },
        );
        Ok(Reservation {
            core: self.clone(),
            _not_send_sync: std::marker::PhantomData,
        })
    }

    fn acquire<'a>(&'a self, id: &'a E) -> Result<LockedId<'a, E>, LockError> {
        let tid = std::thread::current().id();
        let mut declared = self.declared.lock().unwrap();
        let entry = declared
            .get_mut(&tid)
            .filter(|entry| entry.is_declared(id))
            .ok_or(LockError::NotDeclared)?;
        if !entry.locked.insert(id.clone()) {
            return Err(LockError::AlreadyLocked);
        }
        Ok(LockedId { core: self, id })
    }

    fn release(&self, release: Release<'_, E>) {
        let tid = std::thread::current().id();
        let mut declared = self.declared.lock().unwrap();
        let entry = declared
            .get_mut(&tid)
            .expect("guard requires a reservation");
        match release {
            Release::Lock(id) => {
                entry.locked.remove(id);
            }
            Release::Declaration => entry.active = false,
        }
        if !entry.active && entry.locked.is_empty() {
            declared.remove(&tid);
            self.condvar.notify_all();
        }
    }

    pub(crate) fn is_declared(&self, resource: &E) -> bool {
        let tid = std::thread::current().id();
        self.declared
            .lock()
            .unwrap()
            .get(&tid)
            .is_some_and(|entry| entry.is_declared(resource))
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
    id: &'a E,
}

impl<E: Eq + Hash + Clone + Debug> Drop for LockedId<'_, E> {
    fn drop(&mut self) {
        self.core.release(Release::Lock(self.id));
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

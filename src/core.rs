use crate::{DeclareError, LockError};
use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use std::hash::Hash;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::ThreadId;

#[derive(Debug)]
pub(crate) struct Core<E: Eq + Hash + Clone + Debug> {
    declared: Mutex<HashMap<ThreadId, HashSet<E>>>,
    condvar: Condvar,
    #[cfg(test)]
    waiting: std::sync::OnceLock<std::sync::mpsc::Sender<ThreadId>>,
    locked: Mutex<HashSet<E>>,
}

impl<E: Eq + Hash + Clone + Debug> Core<E> {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            declared: Mutex::new(HashMap::new()),
            condvar: Condvar::new(),
            #[cfg(test)]
            waiting: std::sync::OnceLock::new(),
            locked: Mutex::new(HashSet::new()),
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
            .any(|id| declared.values().any(|ids| ids.contains(id)))
        {
            #[cfg(test)]
            if let Some(waiting) = self.waiting.get() {
                // Notify under the declaration mutex so a release cannot race ahead of wait.
                let _ = waiting.send(tid);
            }
            declared = self.condvar.wait(declared).unwrap();
        }

        declared.insert(tid, resources.iter().cloned().collect());
        Ok(Reservation {
            core: self.clone(),
            _not_send_sync: std::marker::PhantomData,
        })
    }

    fn acquire(&self, id: &E) -> Result<(), LockError> {
        if !self.is_declared(id) {
            return Err(LockError::NotDeclared);
        }
        if !self.locked.lock().unwrap().insert(id.clone()) {
            return Err(LockError::AlreadyLocked);
        }
        Ok(())
    }

    fn release(&self, resource: &E) {
        self.locked.lock().unwrap().remove(resource);
    }

    pub(crate) fn is_declared(&self, resource: &E) -> bool {
        let tid = std::thread::current().id();
        self.declared
            .lock()
            .unwrap()
            .get(&tid)
            .is_some_and(|set| set.contains(resource))
    }
}

#[cfg(test)]
impl<E: Eq + Hash + Clone + Debug> Core<E> {
    pub(crate) fn is_idle(&self) -> bool {
        self.locked.lock().unwrap().is_empty()
    }

    pub(crate) fn notify_on_wait(&self, notify: std::sync::mpsc::Sender<ThreadId>) {
        self.waiting.set(notify).unwrap();
    }

    pub(crate) fn has_declaration(&self, tid: ThreadId) -> bool {
        self.declared.lock().unwrap().contains_key(&tid)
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
        let tid = std::thread::current().id();
        let mut declared = self.core.declared.lock().unwrap();
        declared.remove(&tid);
        self.core.condvar.notify_all();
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
        self.core.acquire(&self.resource_type)?;
        let guard = self.resource.lock().map_err(|_| {
            self.core.release(&self.resource_type);
            LockError::LockFailed
        })?;
        Ok(Held {
            guard,
            resource_type: self.resource_type.clone(),
            core: self.core.clone(),
        })
    }
}

#[derive(Debug)]
pub(crate) struct Held<'a, E: Eq + Hash + Clone + Debug, R> {
    guard: MutexGuard<'a, R>,
    resource_type: E,
    core: Arc<Core<E>>,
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

impl<'a, E: Eq + Hash + Clone + Debug, R> Drop for Held<'a, E, R> {
    fn drop(&mut self) {
        self.core.release(&self.resource_type);
    }
}

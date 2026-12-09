use crate::model::SearchResult;
use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

type SharedResult = Result<Arc<Vec<SearchResult>>, String>;

struct Cell {
    state: Mutex<Option<SharedResult>>,
    notify: Notify,
}

impl Cell {
    fn new() -> Self {
        Self {
            state: Mutex::new(None),
            notify: Notify::new(),
        }
    }
    fn set(&self, v: SharedResult) {
        let mut slot = self.state.lock().unwrap();
        if slot.is_none() {
            *slot = Some(v);
        }
        drop(slot);
        self.notify.notify_waiters();
    }
    async fn wait(&self) -> SharedResult {
        loop {
            let notified = pin!(self.notify.notified());
            let mut notified = notified;
            // Register interest BEFORE checking state to avoid missed wakeups.
            let _enabled = notified.as_mut().enable();
            if let Some(v) = self.state.lock().unwrap().clone() {
                return v;
            }
            notified.await;
        }
    }
}

/// Drop guard for a leader execution: if the leader future is dropped
/// (client cancellation, task abort, panic-unwind) the cell is completed
/// with an error and the map entry removed — followers are released with
/// that error instead of hanging forever, and later calls can re-lead.
type LeaderMap<K> = Arc<Mutex<HashMap<K, Arc<Cell>>>>;

struct LeaderGuard<K: Eq + Hash> {
    map: Option<LeaderMap<K>>,
    key: Option<K>,
    cell: Arc<Cell>,
    finished: bool,
}

impl<K: Eq + Hash> LeaderGuard<K> {
    fn finish(mut self, value: SharedResult) {
        self.cell.set(value);
        self.finished = true;
        self.remove_entry();
    }
    fn remove_entry(&mut self) {
        if let (Some(map), Some(key)) = (self.map.take(), self.key.take()) {
            let mut map = map.lock().unwrap();
            let is_ours = map
                .get(&key)
                .map(|c| Arc::ptr_eq(c, &self.cell))
                .unwrap_or(false);
            if is_ours {
                map.remove(&key);
            }
        }
    }
}

impl<K: Eq + Hash> Drop for LeaderGuard<K> {
    fn drop(&mut self) {
        if !self.finished {
            self.cell.set(Err("singleflight leader cancelled".into()));
            self.remove_entry();
        }
    }
}

/// Coalesces concurrent identical work (singleflight): parallel agents
/// asking the same query share exactly one execution. Followers wait on
/// the leader's cell. Callers SHOULD also wrap `do_call` in a deadline
/// (engine does) so a wedged leader cannot hold followers indefinitely;
/// the drop guard covers leader cancellation regardless.
pub struct SingleFlight<K> {
    map: LeaderMap<K>,
}

impl<K: Hash + Eq + Clone + Send + Sync + 'static> SingleFlight<K> {
    pub fn new() -> Self {
        Self {
            map: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn do_call<F, Fut>(&self, key: K, fut: F) -> SharedResult
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Vec<SearchResult>, String>>,
    {
        let (cell, leader) = {
            let mut map = self.map.lock().unwrap();
            if let Some(c) = map.get(&key) {
                (c.clone(), false)
            } else {
                let c = Arc::new(Cell::new());
                map.insert(key.clone(), c.clone());
                (c, true)
            }
        };
        if leader {
            let guard = LeaderGuard {
                map: Some(self.map.clone()),
                key: Some(key),
                cell: cell.clone(),
                finished: false,
            };
            let out = fut().await;
            let stored = out.map(Arc::new);
            guard.finish(stored.clone());
            stored
        } else {
            cell.wait().await
        }
    }
}

impl<K> Default for SingleFlight<K> {
    fn default() -> Self {
        Self {
            map: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn coalesces_concurrent_calls() {
        let sf: SingleFlight<String> = SingleFlight::new();
        let counter = Arc::new(AtomicUsize::new(0));
        let make = |counter: Arc<AtomicUsize>| {
            move || {
                let c = counter.clone();
                async move {
                    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    Ok::<_, String>(vec![SearchResult::new(
                        "https://e.example/",
                        "t",
                        "s",
                        "test",
                    )])
                }
            }
        };
        let (a, b) = tokio::join!(
            sf.do_call("k".to_string(), make(counter.clone())),
            sf.do_call("k".to_string(), make(counter.clone()))
        );
        assert_eq!(a.unwrap().len(), 1);
        assert_eq!(b.unwrap().len(), 1);
        assert_eq!(
            counter.load(Ordering::SeqCst),
            1,
            "leader must run exactly once"
        );
    }

    #[tokio::test]
    async fn dropped_leader_releases_followers_and_allows_relead() {
        let sf = Arc::new(SingleFlight::<String>::new());
        // Leader whose future we abandon mid-flight (simulates client cancel):
        let sf_leader = sf.clone();
        let leader = tokio::spawn(async move {
            sf_leader
                .do_call("k".to_string(), || async {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    Ok::<_, String>(vec![])
                })
                .await
        });
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        leader.abort();
        let _ = leader.await;
        // A later identical call must re-lead and succeed (not join a zombie cell).
        let out = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            sf.do_call("k".to_string(), || async {
                Ok::<_, String>(vec![SearchResult::new(
                    "https://e.example/",
                    "t",
                    "s",
                    "test",
                )])
            }),
        )
        .await
        .expect("re-lead must not hang")
        .unwrap();
        assert_eq!(out.len(), 1);
    }
}

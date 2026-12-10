use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

pub type SharedResult<V> = Result<Arc<V>, String>;

/// Sentinel: leader was cancelled before completing. Followers seeing this
/// MUST retry leadership instead of receiving a spurious failure.
pub const LEADER_CANCELLED: &str = "singleflight leader cancelled";

struct Cell<V> {
    state: Mutex<Option<SharedResult<V>>>,
    notify: Notify,
}

impl<V> Cell<V> {
    fn new() -> Self {
        Self {
            state: Mutex::new(None),
            notify: Notify::new(),
        }
    }
    fn set(&self, v: SharedResult<V>) {
        let mut slot = self.state.lock().unwrap();
        if slot.is_none() {
            *slot = Some(v);
        }
        drop(slot);
        self.notify.notify_waiters();
    }
    async fn wait(&self) -> SharedResult<V> {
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

type LeaderMap<K, V> = Arc<Mutex<HashMap<K, Arc<Cell<V>>>>>;

/// Drop guard for a leader execution: if the leader future is dropped
/// (client cancellation, caller timeout, panic-unwind) the cell is
/// completed with LEADER_CANCELLED and the map entry removed. Waiting
/// followers observe the sentinel and one of them is promoted to leader
/// (see `do_call` loop), so a cancelled leader never poisons the key
/// while followers remain. The guard cannot evict a newer leader's cell
/// (`Arc::ptr_eq` check).
struct LeaderGuard<K: Eq + Hash, V> {
    map: Option<LeaderMap<K, V>>,
    key: Option<K>,
    cell: Arc<Cell<V>>,
    finished: bool,
}

impl<K: Eq + Hash, V> LeaderGuard<K, V> {
    fn finish(mut self, value: SharedResult<V>) {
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

impl<K: Eq + Hash, V> Drop for LeaderGuard<K, V> {
    fn drop(&mut self) {
        if !self.finished {
            self.cell.set(Err(LEADER_CANCELLED.into()));
            self.remove_entry();
        }
    }
}

/// Coalesces concurrent identical work (singleflight): parallel agents
/// asking the same key share exactly one execution. Followers wait on the
/// leader's cell; if the leader is cancelled while followers wait, one
/// follower is promoted and re-executes. Callers should still wrap
/// `do_call` in a deadline so a wedged leader cannot hold followers
/// indefinitely (promotion bounds it to one extra execution per cancel).
pub struct SingleFlight<K, V> {
    map: LeaderMap<K, V>,
    leaders: std::sync::atomic::AtomicU64,
    followers: std::sync::atomic::AtomicU64,
    promotions: std::sync::atomic::AtomicU64,
}

impl<K: Hash + Eq + Clone + Send + Sync + 'static, V: Send + Sync + 'static> SingleFlight<K, V> {
    pub fn new() -> Self {
        Self {
            map: Arc::new(Mutex::new(HashMap::new())),
            leaders: std::sync::atomic::AtomicU64::new(0),
            followers: std::sync::atomic::AtomicU64::new(0),
            promotions: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// (leaders started, follower waits, follower promotions)
    pub fn stats(&self) -> crate::metrics::FlightMetrics {
        use std::sync::atomic::Ordering::Relaxed;
        crate::metrics::FlightMetrics {
            leaders: self.leaders.load(Relaxed),
            followers: self.followers.load(Relaxed),
            promotions: self.promotions.load(Relaxed),
        }
    }

    pub async fn do_call<F, Fut>(&self, key: K, fut: F) -> SharedResult<V>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<V, String>>,
    {
        let mut fut = Some(fut);
        let mut was_follower = false;
        loop {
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
                // Count once per invocation outcome: initial leaders vs
                // successful follower promotions (not per cancel-observer).
                if was_follower {
                    self.promotions
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                } else {
                    self.leaders
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                let f = fut.take().expect("leader must own the future factory");
                let guard = LeaderGuard {
                    map: Some(self.map.clone()),
                    key: Some(key.clone()),
                    cell: cell.clone(),
                    finished: false,
                };
                let out = f().await;
                let stored = out.map(Arc::new);
                guard.finish(stored.clone());
                return stored;
            } else {
                if !was_follower {
                    self.followers
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    was_follower = true;
                }
                let res = cell.wait().await;
                match &res {
                    Err(e) if e == LEADER_CANCELLED => {
                        // Leader died while we waited: loop and try to
                        // become the new leader with our own future.
                        continue;
                    }
                    _ => return res,
                }
            }
        }
    }
}

impl<K, V> Default for SingleFlight<K, V> {
    fn default() -> Self {
        Self {
            map: Arc::new(Mutex::new(HashMap::new())),
            leaders: std::sync::atomic::AtomicU64::new(0),
            followers: std::sync::atomic::AtomicU64::new(0),
            promotions: std::sync::atomic::AtomicU64::new(0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SearchResult;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn coalesces_concurrent_calls() {
        let sf: SingleFlight<String, Vec<SearchResult>> = SingleFlight::new();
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
        let sf = Arc::new(SingleFlight::<String, Vec<SearchResult>>::new());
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

    #[tokio::test]
    async fn waiting_follower_is_promoted_when_leader_cancelled() {
        // Leader resilience: a follower ALREADY WAITING when the leader is
        // aborted must be promoted and succeed with its own future, not
        // receive "leader cancelled".
        let sf = Arc::new(SingleFlight::<String, Vec<SearchResult>>::new());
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
        let sf_follower = sf.clone();
        let follower = tokio::spawn(async move {
            sf_follower
                .do_call("k".to_string(), || async {
                    Ok::<_, String>(vec![SearchResult::new(
                        "https://e.example/promoted",
                        "t",
                        "s",
                        "test",
                    )])
                })
                .await
        });
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        leader.abort();
        let _ = leader.await;
        let out = tokio::time::timeout(std::time::Duration::from_secs(3), follower)
            .await
            .expect("follower must complete")
            .unwrap()
            .unwrap();
        assert_eq!(out.len(), 1);
        assert!(
            out[0].url.contains("promoted"),
            "follower must lead with its own result"
        );
    }
}

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

/// Host-local capacity reservation for isolated managed ACP sessions.
/// Reservation happens before spawning a child and is released on every drop.
#[derive(Clone, Debug)]
pub struct SessionCapacity {
    limit: usize,
    active: Arc<AtomicUsize>,
}

impl SessionCapacity {
    pub const DEFAULT_LIMIT: usize = 8;

    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            active: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn reserve(&self) -> Option<Reservation> {
        loop {
            let current = self.active.load(Ordering::Acquire);
            if current >= self.limit {
                return None;
            }
            if self
                .active
                .compare_exchange(current, current + 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return Some(Reservation {
                    capacity: self.clone(),
                });
            }
        }
    }

    pub fn active(&self) -> usize {
        self.active.load(Ordering::Acquire)
    }
}

pub struct Reservation {
    capacity: SessionCapacity,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.capacity.active.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_is_atomic_and_released() {
        let capacity = SessionCapacity::new(1);
        let reservation = capacity.reserve().expect("first reservation");
        assert!(capacity.reserve().is_none());
        drop(reservation);
        assert_eq!(capacity.active(), 0);
    }
}

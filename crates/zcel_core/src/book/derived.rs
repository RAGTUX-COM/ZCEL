//! A value with something worked out from it, kept until the value is
//! next written to.

use std::ops::{Deref, DerefMut};
use std::sync::OnceLock;

/// `T` together with a `D` derived from it on demand. Reading goes
/// through `Deref`; any write goes through `DerefMut`, which drops the
/// derived value, so it can never describe an older `T`. A clone starts
/// without one.
#[derive(Debug, Default)]
pub(super) struct Derived<T, D> {
    value: T,
    derived: OnceLock<D>,
}

impl<T, D> Derived<T, D> {
    /// What `derive` makes of the value, worked out once per state of it.
    pub fn derived(&self, derive: impl FnOnce(&T) -> D) -> &D {
        self.derived.get_or_init(|| derive(&self.value))
    }
}

impl<T: Clone, D> Clone for Derived<T, D> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            derived: OnceLock::new(),
        }
    }
}

impl<T, D> From<T> for Derived<T, D> {
    fn from(value: T) -> Self {
        Self {
            value,
            derived: OnceLock::new(),
        }
    }
}

impl<T, D> Deref for Derived<T, D> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T, D> DerefMut for Derived<T, D> {
    fn deref_mut(&mut self) -> &mut T {
        self.derived.take();
        &mut self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_drops_what_was_derived() {
        let mut list: Derived<Vec<u32>, u32> = vec![1, 2, 3].into();
        assert_eq!(*list.derived(|v| v.iter().sum()), 6);
        assert_eq!(*list.derived(|_| 0), 6, "kept while nothing is written");
        list.push(4);
        assert_eq!(*list.derived(|v| v.iter().sum()), 10);
        assert_eq!(*list.clone().derived(|_| 0), 0, "a clone starts afresh");
    }
}

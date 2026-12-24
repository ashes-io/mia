use std::{ops::Index, sync::Arc};

/// A list that grows without end and seldom changes. Its copies share everything in it, so
/// neither a copy nor a change takes long, however much there is.
#[derive(Debug, PartialEq)]
pub struct SharedList<T>(Arc<Vec<Arc<T>>>);

impl<T> SharedList<T> {
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> + ExactSizeIterator {
        self.0.iter().map(|entry| &**entry)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn last(&self) -> Option<&T> {
        self.iter().next_back()
    }

    pub fn push(&mut self, entry: T) {
        Arc::make_mut(&mut self.0).push(Arc::new(entry));
    }

    /// Replaces the entry at this place, or adds one after the last.
    pub fn put(&mut self, place: usize, entry: T) {
        match Arc::make_mut(&mut self.0).get_mut(place) {
            Some(it) => *it = Arc::new(entry),
            None => self.push(entry),
        }
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        Arc::make_mut(&mut self.0).retain(|entry| keep(entry));
    }

    /// The first entry that `is` the one, to be changed. Copies of the list keep it as it was.
    pub fn edit(&mut self, is: impl Fn(&T) -> bool) -> Option<&mut T>
    where
        T: Clone,
    {
        let place = self.iter().position(is)?;
        Some(Arc::make_mut(&mut Arc::make_mut(&mut self.0)[place]))
    }

    /// The entry with this key, if the list is in the order of its keys.
    pub fn at_key<K: Ord>(&self, key: &K, key_of: impl Fn(&T) -> K) -> Option<&T> {
        let place = self.0.binary_search_by_key(key, |entry| key_of(entry));
        place.ok().map(|place| &self[place])
    }
}

impl<T> Clone for SharedList<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Default for SharedList<T> {
    fn default() -> Self {
        Self(Arc::default())
    }
}

impl<T> From<Vec<T>> for SharedList<T> {
    fn from(entries: Vec<T>) -> Self {
        Self(Arc::new(entries.into_iter().map(Arc::new).collect()))
    }
}

impl<T> Index<usize> for SharedList<T> {
    type Output = T;

    fn index(&self, place: usize) -> &T {
        &self.0[place]
    }
}

#[cfg(test)]
mod tests {
    use std::ptr;

    use super::*;

    #[test]
    fn a_copy_shares_all_that_has_not_changed_since() {
        let old = SharedList::from(vec![1, 2, 3]);
        let mut new = old.clone();
        *new.edit(|entry| *entry == 2).unwrap() = 20;
        new.push(4);
        assert_eq!(new.edit(|entry| *entry == 2), None);
        assert!(old.iter().eq(&[1, 2, 3]) && new.iter().eq(&[1, 20, 3, 4]));
        assert!(ptr::eq(&old[0], &new[0]) && ptr::eq(&old[2], &new[2]));
    }

    #[test]
    fn entries_are_replaced_and_taken_out_without_a_change_to_copies() {
        let old = SharedList::from(vec![1, 2, 3]);
        let mut new = old.clone();
        new.put(0, 10);
        new.put(3, 4);
        new.retain(|entry| *entry != 2);
        assert!(old.iter().eq(&[1, 2, 3]) && new.iter().eq(&[10, 3, 4]));
        assert!(ptr::eq(&old[2], &new[1]));
    }

    #[test]
    fn an_entry_is_found_by_its_place_in_the_order() {
        let list = SharedList::from(vec![(1, 'a'), (4, 'b'), (9, 'c')]);
        let at = |key: i32| list.at_key(&key, |entry| entry.0).map(|entry| entry.1);
        assert_eq!(
            [at(1), at(4), at(9), at(5)],
            [Some('a'), Some('b'), Some('c'), None]
        );
    }
}

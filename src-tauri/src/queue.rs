//! Pure queue logic: a "context" (the list you pressed play in) plus a manual "up next" list.
use crate::model::Repeat;
use std::collections::VecDeque;

#[derive(Default)]
pub struct Queue {
    context: Vec<String>,
    /// Play order as indices into `context` (identity unless shuffled).
    order: Vec<usize>,
    pos: usize,
    manual: VecDeque<String>,
    current: Option<String>,
    on_manual: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
}

impl Queue {
    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    pub fn play(&mut self, context: Vec<String>, start: usize) {
        if context.is_empty() {
            return;
        }
        let start = start.min(context.len() - 1);
        self.context = context;
        self.order = (0..self.context.len()).collect();
        self.pos = start;
        if self.shuffle {
            self.shuffle_keeping(start);
        }
        self.current = Some(self.context[start].clone());
        self.on_manual = false;
    }

    fn shuffle_keeping(&mut self, first: usize) {
        let mut rest: Vec<usize> = (0..self.context.len()).filter(|&i| i != first).collect();
        fastrand::shuffle(&mut rest);
        self.order = std::iter::once(first).chain(rest).collect();
        self.pos = 0;
    }

    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        let Some(&idx) = self.order.get(self.pos) else { return };
        if on {
            self.shuffle_keeping(idx);
        } else {
            self.order = (0..self.context.len()).collect();
            self.pos = idx;
        }
    }

    pub fn add(&mut self, id: String) {
        self.manual.push_back(id);
    }

    pub fn remove_upcoming(&mut self, index: usize) {
        if index < self.manual.len() {
            self.manual.remove(index);
        } else {
            let at = self.pos + 1 + (index - self.manual.len());
            if at < self.order.len() {
                self.order.remove(at);
            }
        }
    }

    /// Jump to the n-th upcoming entry.
    pub fn jump(&mut self, index: usize) -> Option<String> {
        if index < self.manual.len() {
            self.manual.drain(..index);
        } else {
            let skip = index - self.manual.len();
            if self.pos + 1 + skip >= self.order.len() {
                return None;
            }
            self.manual.clear();
            self.pos += skip;
        }
        self.next(false)
    }

    pub fn upcoming(&self, limit: usize) -> Vec<String> {
        let rest = self.order.iter().skip(self.pos + 1).map(|&i| self.context[i].clone());
        self.manual.iter().cloned().chain(rest).take(limit).collect()
    }

    /// `auto` is true when the track ended on its own (so repeat-one applies).
    pub fn next(&mut self, auto: bool) -> Option<String> {
        if auto && self.repeat == Repeat::One && self.current.is_some() {
            return self.current.clone();
        }
        if let Some(id) = self.manual.pop_front() {
            self.on_manual = true;
            self.current = Some(id);
        } else if self.pos + 1 < self.order.len() {
            self.pos += 1;
            self.on_manual = false;
            self.current = Some(self.context[self.order[self.pos]].clone());
        } else if self.repeat != Repeat::Off && !self.order.is_empty() {
            if self.shuffle {
                fastrand::shuffle(&mut self.order);
            }
            self.pos = 0;
            self.on_manual = false;
            self.current = Some(self.context[self.order[0]].clone());
        } else {
            return None;
        }
        self.current.clone()
    }

    pub fn prev(&mut self) -> Option<String> {
        if !self.on_manual {
            if self.pos > 0 {
                self.pos -= 1;
            } else if self.repeat == Repeat::All && !self.order.is_empty() {
                self.pos = self.order.len() - 1;
            }
        }
        self.on_manual = false;
        if let Some(&i) = self.order.get(self.pos) {
            self.current = Some(self.context[i].clone());
        }
        self.current.clone()
    }

    pub fn clear(&mut self) {
        let (shuffle, repeat) = (self.shuffle, self.repeat);
        *self = Queue { shuffle, repeat, ..Queue::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ids(s: &str) -> Vec<String> {
        s.chars().map(String::from).collect()
    }

    #[test]
    fn order_repeat_and_manual() {
        let mut q = Queue::default();
        q.play(ids("abc"), 0);
        q.add("x".into());
        assert_eq!(q.upcoming(9), ids("xbc"));
        assert_eq!(q.next(true).unwrap(), "x");
        assert_eq!(q.next(true).unwrap(), "b");
        assert_eq!(q.next(true).unwrap(), "c");
        assert_eq!(q.next(true), None);
        q.repeat = Repeat::All;
        assert_eq!(q.next(true).unwrap(), "a");
        assert_eq!(q.prev().unwrap(), "c");
        q.repeat = Repeat::One;
        assert_eq!(q.next(true).unwrap(), "c");
        assert_eq!(q.next(false).unwrap(), "a");
    }

    #[test]
    fn prev_from_manual_returns_to_context() {
        let mut q = Queue::default();
        q.play(ids("abc"), 1);
        q.add("x".into());
        q.next(false);
        assert_eq!(q.prev().unwrap(), "b");
    }

    #[test]
    fn shuffle_keeps_current_and_every_track() {
        let mut q = Queue::default();
        q.play(ids("abcdefgh"), 3);
        q.set_shuffle(true);
        assert_eq!(q.current(), Some("d"));
        let mut all = q.upcoming(20);
        all.push("d".into());
        all.sort();
        assert_eq!(all, ids("abcdefgh"));
        q.set_shuffle(false);
        assert_eq!(q.upcoming(20), ids("efgh"));
    }

    #[test]
    fn jump_and_remove() {
        let mut q = Queue::default();
        q.play(ids("abcd"), 0);
        q.add("x".into());
        q.remove_upcoming(1); // b
        assert_eq!(q.upcoming(9), ids("xcd"));
        assert_eq!(q.jump(1).unwrap(), "c");
        assert_eq!(q.upcoming(9), ids("d"));
        assert_eq!(q.jump(5), None);
    }
}

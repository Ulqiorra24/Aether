use gtk::{glib, prelude::*};
use std::{cell::RefCell, collections::VecDeque, rc::Rc, time::Duration};

pub struct Toasts {
    label: glib::WeakRef<gtk::Label>,
    pending: RefCell<VecDeque<(&'static str, Duration)>>,
    timer: RefCell<Option<glib::SourceId>>,
}

impl Toasts {
    pub fn attach(overlay: &gtk::Overlay) -> Rc<Self> {
        let label = crate::label("", "toast");
        label.set_halign(gtk::Align::Center);
        label.set_valign(gtk::Align::End);
        label.set_margin_bottom(24);
        label.set_visible(false);
        label.set_can_target(false);
        overlay.add_overlay(&label);
        Rc::new(Self {
            label: label.downgrade(),
            pending: RefCell::new(VecDeque::new()),
            timer: RefCell::new(None),
        })
    }

    pub fn replace(self: &Rc<Self>, text: &'static str, seconds: u64) {
        if let Some(timer) = self.timer.borrow_mut().take() { timer.remove(); }
        self.pending.borrow_mut().clear();
        self.push(text, seconds);
    }

    pub fn push(self: &Rc<Self>, text: &'static str, seconds: u64) {
        self.pending.borrow_mut().push_back((text, Duration::from_secs(seconds)));
        if self.timer.borrow().is_none() { self.advance(); }
    }

    fn advance(self: &Rc<Self>) {
        let Some(label) = self.label.upgrade() else { return; };
        let Some((text, duration)) = self.pending.borrow_mut().pop_front() else {
            label.set_visible(false);
            return;
        };
        label.set_text(text);
        label.set_visible(true);
        let queue = self.clone();
        let timer = glib::timeout_add_local_once(duration, move || {
            queue.timer.borrow_mut().take();
            queue.advance();
        });
        *self.timer.borrow_mut() = Some(timer);
    }
}

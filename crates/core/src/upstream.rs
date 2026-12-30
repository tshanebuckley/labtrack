//! The lab's server, as the store sees it.
//!
//! The store cannot reach for `labtrack-server` itself — that crate is built on this one — so what
//! it knows is this: somewhere entries can be sent, which either takes them, is not there, or says
//! no. Those three are not the same thing and must not be treated alike, which is the whole reason
//! this is an answer rather than a `Result`:
//!
//! - **taken**: the server has it, and it is the lab's record now.
//! - **out of reach**: the network, a sleeping server, a laptop in a tissue culture room. The entry
//!   is kept and sent later, and the person carries on.
//! - **refused**: the server understood perfectly and said no — the experiment is checked out to
//!   somebody else. Then the entry must not be written down here either, because it would be a
//!   record of something the person was not allowed to do, and no merge afterwards can mend that.

use crate::event::Event;

/// What became of entries handed to the server.
#[derive(Debug, Clone, PartialEq)]
pub enum Sent {
    Taken,
    OutOfReach(String),
    Refused(String),
}

/// Somewhere entries go besides the file on this computer.
pub trait Upstream: Send {
    /// Hand these over. Handing over the same entry twice is not a failure: a laptop catching up
    /// after a save that was cut in half will do exactly that.
    fn append(&mut self, events: &[Event]) -> Sent;

    /// Who is holding a graph now, if anyone. `None` where the server cannot be reached, which is
    /// not the same as nobody holding it and must not be shown as though it were.
    fn held_by(&mut self, track: uuid::Uuid) -> Option<crate::lease::Lease>;

    /// What time the server makes it, in UTC.
    ///
    /// The clock that matters is the server's, not the one on a laptop that may be minutes out,
    /// or hours, or set to last Tuesday. `None` while it cannot be reached, and then the machine's
    /// own clock is all there is.
    fn now(&mut self) -> Option<chrono::DateTime<chrono::Utc>>;

    /// What this lab fills in by default, keyed by `<condition>.<field>`.
    ///
    /// `None` where the server cannot be reached, which is not the same as the lab having none:
    /// a laptop that has them from last time goes on using those rather than emptying every field
    /// the moment the network does.
    fn defaults(&mut self) -> Option<std::collections::BTreeMap<String, String>>;

    /// Set one of the lab's defaults, for everybody. `false` where the server cannot be reached.
    fn set_default(&mut self, key: &str, value: &str) -> bool;

    /// Hold a graph until that moment: check it out, or push back when it would lapse.
    ///
    /// The same thing either way, which is why it is one method. A graph cannot be checked out
    /// before it exists, since starting it is what gives it its name, so starting one here holds
    /// it; and working on one holds it again, further out, so it does not lapse under the person
    /// doing the work.
    fn hold(&mut self, track: uuid::Uuid, until: chrono::DateTime<chrono::Utc>) -> Sent;
}

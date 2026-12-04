//! The Connection manager (spec §5): the Connection lifecycle as a pure state machine. Inputs are
//! user intents and what the radio reports; outputs are effects for the runtime to carry out.

use std::time::Duration;

use crate::device::{Advert, DeviceId};

#[derive(Clone, Debug, PartialEq)]
pub enum ConnState {
    /// First run, or after Disconnect, Stop looking or Cancel. `not_found`: a first connect found nothing.
    NotConnected { not_found: bool },
    /// First connect: scanning for any GO 2.
    Searching,
    /// First connect found several GO 2s; the user picks one. Strongest signal first.
    Picking(Vec<Advert>),
    /// Waiting for the Remembered Device to advertise. No time limit.
    Looking,
    /// Connect → discover → subscribe (~2–4 s).
    Connecting(DeviceId),
    Connected(DeviceId),
    /// The link dropped (or went silent, or the PC woke up): one immediate attempt, then Looking.
    Reconnecting(DeviceId),
}

/// No notification for this long while Connected and off the charger is a dropped Connection.
pub const SILENCE: Duration = Duration::from_secs(10);
/// First connect gives up after this long with no GO 2 in range.
pub const SEARCH_LIMIT: Duration = Duration::from_secs(10);
/// After the first GO 2 is found, wait this long for others before choosing.
pub const GATHER: Duration = Duration::from_millis(1500);

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// User: Connect.
    Connect,
    /// User: Disconnect.
    Disconnect,
    /// User: Stop looking.
    StopLooking,
    /// User: Cancel (while Searching, Picking, Connecting or Reconnecting).
    Cancel,
    /// User picked a GO 2 from the picker.
    Pick(DeviceId),
    /// User: Forget this device…
    Forget,
    /// A GO 2 advertised.
    Advert(Advert),
    ConnectSucceeded { attempt: u64 },
    ConnectFailed { attempt: u64 },
    /// The link dropped without us asking.
    LinkDropped,
    /// Any notification from the Device.
    Notification,
    /// The Device went on or came off the charger.
    OnCharger(bool),
    /// The PC resumed from sleep.
    Resumed,
    Tick,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    StartScan,
    StopScan,
    /// Connect to `id`; report back with this attempt number. Drops any existing link first.
    Connect { id: DeviceId, attempt: u64 },
    /// Release the Device.
    Disconnect,
    /// Give up the connection attempt in progress, releasing the Device if it got that far.
    AbortConnect,
    /// Store (or clear) the Remembered Device.
    Remember(Option<DeviceId>),
}

pub struct ConnectionManager {
    state: ConnState,
    remembered: Option<DeviceId>,
    attempt: u64,
    last_heard: Duration,
    on_charger: bool,
    /// First connect: when the search began, and what it has found (first seen at).
    search_started: Duration,
    found: Vec<Advert>,
    first_found_at: Option<Duration>,
}

impl ConnectionManager {
    pub fn new(remembered: Option<DeviceId>) -> Self {
        Self {
            state: ConnState::NotConnected { not_found: false },
            remembered,
            attempt: 0,
            last_heard: Duration::ZERO,
            on_charger: false,
            search_started: Duration::ZERO,
            found: vec![],
            first_found_at: None,
        }
    }

    pub fn state(&self) -> ConnState {
        self.state.clone()
    }

    pub fn remembered(&self) -> Option<&DeviceId> {
        self.remembered.as_ref()
    }

    /// At startup: go Looking if there is a Remembered Device and Connect automatically is on.
    pub fn start(&mut self, connect_automatically: bool, _now: Duration) -> Vec<Effect> {
        if connect_automatically && self.remembered.is_some() {
            self.look()
        } else {
            vec![]
        }
    }

    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Effect> {
        use ConnState as S;
        match (&self.state, input) {
            (_, Input::Notification) => {
                self.last_heard = now;
                vec![]
            }
            (_, Input::OnCharger(on)) => {
                self.on_charger = on;
                self.last_heard = now;
                vec![]
            }
            (_, Input::Forget) => {
                let mut e = self.release();
                self.remembered = None;
                e.push(Effect::Remember(None));
                e
            }

            (S::NotConnected { .. }, Input::Connect) => {
                if self.remembered.is_some() {
                    self.look()
                } else {
                    self.state = S::Searching;
                    self.search_started = now;
                    self.found.clear();
                    self.first_found_at = None;
                    vec![Effect::StartScan]
                }
            }

            (S::Searching, Input::Advert(a)) => {
                self.first_found_at.get_or_insert(now);
                match self.found.iter_mut().find(|f| f.id == a.id) {
                    Some(f) => *f = a,
                    None => self.found.push(a),
                }
                vec![]
            }
            (S::Searching, Input::Tick) => match self.first_found_at {
                Some(t) if now.saturating_sub(t) >= GATHER => {
                    let mut found = std::mem::take(&mut self.found);
                    found.sort_by_key(|a| std::cmp::Reverse(a.rssi.unwrap_or(i16::MIN)));
                    let mut e = vec![Effect::StopScan];
                    if found.len() == 1 {
                        e.extend(self.connect(found.remove(0).id));
                    } else {
                        self.state = S::Picking(found);
                    }
                    e
                }
                None if now.saturating_sub(self.search_started) >= SEARCH_LIMIT => {
                    self.state = S::NotConnected { not_found: true };
                    vec![Effect::StopScan]
                }
                _ => vec![],
            },
            (S::Picking(found), Input::Pick(id)) if found.iter().any(|a| a.id == id) => self.connect(id),

            (S::Looking, Input::Advert(a)) if Some(&a.id) == self.remembered.as_ref() => {
                let mut e = vec![Effect::StopScan];
                e.extend(self.connect(a.id));
                e
            }
            (S::Looking, Input::StopLooking) => self.release(),

            (S::Connecting(id) | S::Reconnecting(id), Input::ConnectSucceeded { attempt })
                if attempt == self.attempt =>
            {
                let id = id.clone();
                self.state = S::Connected(id.clone());
                self.last_heard = now;
                if self.remembered.as_ref() != Some(&id) {
                    self.remembered = Some(id.clone());
                    vec![Effect::Remember(Some(id))]
                } else {
                    vec![]
                }
            }
            (S::Connecting(_) | S::Reconnecting(_), Input::ConnectFailed { attempt })
                if attempt == self.attempt =>
            {
                if self.remembered.is_some() {
                    self.look()
                } else {
                    self.state = S::NotConnected { not_found: true };
                    vec![]
                }
            }

            (S::Connected(id), Input::LinkDropped | Input::Resumed) => {
                let id = id.clone();
                self.reconnect(id)
            }
            (S::Connected(id), Input::Tick)
                if !self.on_charger && now.saturating_sub(self.last_heard) >= SILENCE =>
            {
                let id = id.clone();
                self.reconnect(id)
            }
            (S::Connected(_), Input::Disconnect) => self.release(),
            (S::Searching | S::Picking(_) | S::Connecting(_) | S::Reconnecting(_), Input::Cancel) => self.release(),

            _ => vec![],
        }
    }

    /// Back to Not connected from wherever we are, undoing whatever is in progress.
    fn release(&mut self) -> Vec<Effect> {
        let effects = match self.state {
            ConnState::Searching | ConnState::Looking => vec![Effect::StopScan],
            ConnState::Connecting(_) | ConnState::Reconnecting(_) => {
                self.attempt += 1;
                vec![Effect::AbortConnect]
            }
            ConnState::Connected(_) => vec![Effect::Disconnect],
            ConnState::NotConnected { .. } | ConnState::Picking(_) => vec![],
        };
        self.state = ConnState::NotConnected { not_found: false };
        effects
    }

    fn look(&mut self) -> Vec<Effect> {
        self.state = ConnState::Looking;
        vec![Effect::StartScan]
    }

    fn reconnect(&mut self, id: DeviceId) -> Vec<Effect> {
        self.attempt += 1;
        self.state = ConnState::Reconnecting(id.clone());
        vec![Effect::Connect { id, attempt: self.attempt }]
    }

    fn connect(&mut self, id: DeviceId) -> Vec<Effect> {
        self.attempt += 1;
        self.state = ConnState::Connecting(id.clone());
        vec![Effect::Connect { id, attempt: self.attempt }]
    }
}

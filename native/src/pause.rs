#[derive(Clone, Copy, Default)]
pub struct Conditions {
    pub locked: bool,
    pub battery: bool,
    pub covered: bool,
}

#[derive(Default)]
pub struct PausePolicy {
    pub manual: bool,
    allow_battery: bool,
    allow_covered: bool,
}

impl PausePolicy {
    // A user override lasts only for the current occurrence of each condition.
    pub fn resume(&mut self, conditions: Conditions) {
        self.manual = false;
        self.allow_battery = conditions.battery;
        self.allow_covered = conditions.covered;
    }

    pub fn reason(&mut self, c: Conditions) -> Option<&'static str> {
        self.allow_battery &= c.battery;
        self.allow_covered &= c.covered;
        if c.locked {
            Some("系统暂停中")
        } else if self.manual {
            Some("已暂停")
        } else if c.battery && !self.allow_battery {
            Some("电池供电，已暂停")
        } else if c.covered && !self.allow_covered {
            Some("桌面被遮挡，已暂停")
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resume_is_temporary_and_independent_for_each_cause() {
        let mut policy = PausePolicy::default();
        let covered = Conditions {
            covered: true,
            ..Default::default()
        };
        let both = Conditions {
            battery: true,
            ..covered
        };
        assert!(policy.reason(covered).is_some());
        policy.resume(covered);
        assert_eq!(policy.reason(covered), None);
        assert!(policy.reason(both).is_some());
        policy.resume(both);
        assert_eq!(policy.reason(both), None);
        assert_eq!(policy.reason(covered), None);
        assert!(policy.reason(both).is_some());
        assert_eq!(policy.reason(Conditions::default()), None);
        assert!(policy.reason(covered).is_some());
    }

    #[test]
    fn manual_pause_survives_uncover_and_resume_cannot_bypass_lock() {
        let mut policy = PausePolicy {
            manual: true,
            ..Default::default()
        };
        let clear = Conditions::default();
        let locked = Conditions {
            locked: true,
            ..clear
        };
        assert!(policy.reason(locked).is_some());
        assert!(policy.reason(clear).is_some());
        policy.resume(locked);
        assert!(policy.reason(locked).is_some());
        assert_eq!(policy.reason(clear), None);
    }
}

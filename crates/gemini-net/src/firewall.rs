//! Small rule-based inbound firewall.
//!
//! Rules are checked in order; the first rule with the same protocol and
//! port wins. Without a matching rule the packet is allowed. The firewall
//! counts allowed and blocked checks.

/// Maximum number of firewall rules.
pub const MAX_RULES: usize = 8;

/// One firewall rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirewallRule {
    /// IPv4 protocol number (TCP, UDP, ICMP).
    pub protocol: u8,
    /// Destination port (0 for protocols without ports).
    pub port: u16,
    /// True to allow, false to block.
    pub allow: bool,
}

/// Rule-based inbound firewall with counters.
pub struct Firewall {
    rules: [FirewallRule; MAX_RULES],
    count: usize,
    /// Number of inbound packets or connections allowed.
    pub allowed: u32,
    /// Number of inbound packets or connections blocked.
    pub blocked: u32,
}

impl Firewall {
    /// Empty rule set (default allow).
    pub const fn new() -> Self {
        Self {
            rules: [FirewallRule {
                protocol: 0,
                port: 0,
                allow: true,
            }; MAX_RULES],
            count: 0,
            allowed: 0,
            blocked: 0,
        }
    }

    /// Add or replace a rule for `(protocol, port)`.
    ///
    /// Returns `false` when the table is full and the rule is new.
    pub fn add_rule(&mut self, protocol: u8, port: u16, allow: bool) -> bool {
        for index in 0..self.count {
            if self.rules[index].protocol == protocol && self.rules[index].port == port {
                self.rules[index].allow = allow;
                return true;
            }
        }
        if self.count >= MAX_RULES {
            return false;
        }
        self.rules[self.count] = FirewallRule {
            protocol,
            port,
            allow,
        };
        self.count += 1;
        true
    }

    /// Remove the rule for `(protocol, port)`, if present.
    pub fn remove_rule(&mut self, protocol: u8, port: u16) -> bool {
        for index in 0..self.count {
            if self.rules[index].protocol == protocol && self.rules[index].port == port {
                let mut next = index;
                while next + 1 < self.count {
                    self.rules[next] = self.rules[next + 1];
                    next += 1;
                }
                self.count -= 1;
                return true;
            }
        }
        false
    }

    /// Check one inbound packet or connection and update the counters.
    pub fn check(&mut self, protocol: u8, port: u16) -> bool {
        let mut allowed = true;
        for rule in self.rules[..self.count].iter() {
            if rule.protocol == protocol && rule.port == port {
                allowed = rule.allow;
                break;
            }
        }
        if allowed {
            self.allowed = self.allowed.wrapping_add(1);
        } else {
            self.blocked = self.blocked.wrapping_add(1);
        }
        allowed
    }

    /// Active rules in order.
    pub fn rules(&self) -> &[FirewallRule] {
        &self.rules[..self.count]
    }
}

impl Default for Firewall {
    fn default() -> Self {
        Self::new()
    }
}

//! CMOS real-time clock (ports 0x70/0x71) and small calendar helpers.
//!
//! Used by the desktop top bar and calendar panel. All reads are bounded and
//! validated; when the clock is not available or returns impossible values,
//! [`read`] returns `None` and the desktop hides the clock.

/// Date and time read from the RTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    /// Full year (for example 2026).
    pub year: u16,
    /// Month 1..=12.
    pub month: u8,
    /// Day of month 1..=31.
    pub day: u8,
    /// Hour 0..=23.
    pub hour: u8,
    /// Minute 0..=59.
    pub minute: u8,
    /// Second 0..=59.
    pub second: u8,
}

const CMOS_ADDR: u16 = 0x70;
const CMOS_DATA: u16 = 0x71;

fn cmos_read(reg: u8) -> u8 {
    // SAFETY: ports 0x70/0x71 are the standard CMOS index/data pair on PCs.
    unsafe {
        core::arch::asm!(
            "out dx, al",
            in("dx") CMOS_ADDR,
            in("al") reg,
            options(nostack, preserves_flags)
        );
        let value: u8;
        core::arch::asm!(
            "in al, dx",
            in("dx") CMOS_DATA,
            out("al") value,
            options(nostack, preserves_flags)
        );
        value
    }
}

fn bcd_to_bin(value: u8) -> u8 {
    (value & 0x0F) + ((value >> 4) * 10)
}

/// Read the current date and time from the CMOS RTC.
pub fn read() -> Option<DateTime> {
    // Wait for any update-in-progress to finish, then read twice and require
    // equal snapshots so a rollover cannot produce a mixed value.
    let mut previous: Option<[u8; 6]> = None;
    for _ in 0..8 {
        let mut spins = 0u32;
        while cmos_read(0x0A) & 0x80 != 0 {
            spins += 1;
            if spins > 2_000_000 {
                return None;
            }
            core::hint::spin_loop();
        }
        let snapshot = [
            cmos_read(0x00),
            cmos_read(0x02),
            cmos_read(0x04),
            cmos_read(0x07),
            cmos_read(0x08),
            cmos_read(0x09),
        ];
        if previous == Some(snapshot) {
            let reg_b = cmos_read(0x0B);
            let binary = reg_b & 0x04 != 0;
            let hour_24 = reg_b & 0x02 != 0;
            let mut second = snapshot[0];
            let mut minute = snapshot[1];
            let mut hour = snapshot[2];
            let mut day = snapshot[3];
            let mut month = snapshot[4];
            let mut year = snapshot[5];
            let pm = hour & 0x80 != 0;
            hour &= 0x7F;
            if !binary {
                second = bcd_to_bin(second);
                minute = bcd_to_bin(minute);
                hour = bcd_to_bin(hour);
                day = bcd_to_bin(day);
                month = bcd_to_bin(month & 0x7F) | (month & 0x80);
                year = bcd_to_bin(year);
            }
            if !hour_24 {
                let h12 = hour % 12;
                hour = if pm { h12 + 12 } else { h12 };
            }
            let full_year = 2000u16 + u16::from(year);
            let valid = (1..=12).contains(&month)
                && (1..=31).contains(&day)
                && day <= days_in_month(full_year, month)
                && hour < 24
                && minute < 60
                && second < 60;
            if !valid {
                return None;
            }
            return Some(DateTime {
                year: full_year,
                month,
                day,
                hour,
                minute,
                second,
            });
        }
        previous = Some(snapshot);
        for _ in 0..50_000 {
            core::hint::spin_loop();
        }
    }
    None
}

/// True when `year` is a leap year in the Gregorian calendar.
pub const fn is_leap_year(year: u16) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Number of days in `month` (1..=12) of `year`.
pub const fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Day of week for a date: 0 = Sunday, 1 = Monday, ... 6 = Saturday.
/// Uses Sakamoto's algorithm; valid for Gregorian dates.
pub fn weekday(year: u16, month: u8, day: u8) -> u8 {
    const OFFSETS: [u16; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut y = year;
    if month < 3 {
        y -= 1;
    }
    let index = if month == 0 { 0 } else { (month - 1) as usize };
    let index = if index > 11 { 11 } else { index };
    ((y + y / 4 - y / 100 + y / 400 + OFFSETS[index] + day as u16) % 7) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekdays_match_known_dates() {
        // 2026-12-26 is a Saturday; 2026-01-01 is a Thursday.
        assert_eq!(weekday(2026, 12, 26), 6);
        assert_eq!(weekday(2026, 1, 1), 4);
        // 2024-02-29 (leap day) is a Thursday.
        assert_eq!(weekday(2024, 2, 29), 4);
        assert_eq!(weekday(2000, 1, 1), 6);
    }

    #[test]
    fn month_lengths_follow_leap_rules() {
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2026, 12), 31);
        assert_eq!(days_in_month(2026, 11), 30);
        assert_eq!(days_in_month(2026, 13), 0);
    }
}

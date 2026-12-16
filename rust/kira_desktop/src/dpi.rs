//! Pure DPI/coordinate mapping (UIA reports logical units on non-DPI-aware callers).
pub const BASE_DPI: u32 = 96;

pub fn to_physical(v: i32, dpi: u32) -> i32 {
    let dpi = if dpi == 0 { BASE_DPI } else { dpi };
    ((i64::from(v) * i64::from(dpi) + i64::from(BASE_DPI) / 2) / i64::from(BASE_DPI)) as i32
}

pub fn to_logical(v: i32, dpi: u32) -> i32 {
    let dpi = if dpi == 0 { BASE_DPI } else { dpi };
    ((i64::from(v) * i64::from(BASE_DPI) + i64::from(dpi) / 2) / i64::from(dpi)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maps_150_percent_and_round_trips() {
        assert_eq!(to_physical(100, 144), 150);
        assert_eq!(to_logical(150, 144), 100);
        assert_eq!(to_physical(40, 120), 50);
        assert_eq!(to_physical(7, 0), 7);
    }
}

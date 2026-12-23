//! The cooling pad's 91-byte HID feature reports, including report ID.

use std::io;

/// Complete HID feature report, including its leading report ID.
pub(crate) type Report = [u8; 91];

/// Builds a feature report with a three-byte request payload and checksum.
///
/// # Arguments
///
/// * `lighting` - Uses the lighting transaction ID when true, or the fan transaction ID otherwise.
/// * `class` - Device command class byte.
/// * `command` - Command byte within that class.
/// * `payload` - Three request data bytes.
///
/// # Returns
///
/// A complete 91-byte request report with unused bytes set to zero.
///
/// # Panics
///
/// All indexed offsets lie within the fixed-size report, and the payload is
/// exactly the length of the destination slice.
pub(crate) fn request(lighting: bool, class: u8, command: u8, payload: [u8; 3]) -> Report {
    let mut report = [0; 91];
    report[2] = if lighting { 0x1f } else { 0x02 };
    report[6] = 3;
    report[7] = class;
    report[8] = command;
    report[9..12].copy_from_slice(&payload);
    report[89] = checksum(&report);
    report
}

fn checksum(report: &Report) -> u8 {
    report[3..89].iter().fold(0, |xor, byte| xor ^ byte)
}

/// Validates a reply against its request before exposing the payload.
///
/// # Arguments
///
/// * `sent` - Original request report used to match the transaction and command.
/// * `received` - Complete response feature report.
///
/// # Returns
///
/// A borrowed slice of the validated response's payload bytes.
///
/// # Errors
///
/// Returns `InvalidData` for a failed response status, mismatched transaction or
/// command, invalid report ID or trailing byte, incorrect checksum, or payload
/// length outside 1–80 bytes.
///
/// # Panics
///
/// Header and checksum offsets are within every `Report`, and the payload length
/// is checked before slicing, so malformed responses cannot cause an out-of-bounds
/// access.
pub(crate) fn reply<'a>(sent: &Report, received: &'a Report) -> io::Result<&'a [u8]> {
    if received[0] != 0
        || received[1] != 2
        || received[2] != sent[2]
        || received[7..9] != sent[7..9]
        || received[89] != checksum(received)
        || received[90] != 0
        || !(1..=80).contains(&received[6])
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid HID reply",
        ));
    }
    Ok(&received[9..9 + received[6] as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_demand_and_brightness_reports() {
        for (raw, xor) in [(0x36, 0x3d), (0x28, 0x23)] {
            let report = request(false, 0x0d, 1, [1, 5, raw]);
            assert_eq!(&report[..12], &[0, 0, 2, 0, 0, 0, 3, 0x0d, 1, 1, 5, raw]);
            assert_eq!(report[89], xor);
            assert!(report[12..89].iter().all(|&byte| byte == 0));
            assert_eq!(report[90], 0);
        }
        assert_eq!(request(true, 0x0f, 4, [1, 0, 0])[89], 9);
        assert_eq!(request(true, 0x0f, 0x84, [1, 0, 0])[89], 0x89);
    }

    #[test]
    fn rejects_failed_mismatched_and_corrupt_replies() {
        let sent = request(false, 0x0d, 1, [1, 5, 0x36]);
        let mut good = sent;
        good[1] = 2;
        assert_eq!(reply(&sent, &good).unwrap(), [1, 5, 0x36]);
        for index in [0, 1, 2, 6, 7, 8, 9, 89, 90] {
            let mut bad = good;
            bad[index] ^= 1;
            assert!(reply(&sent, &bad).is_err(), "byte {index}");
        }
        good[6] = 81;
        good[89] = checksum(&good);
        assert!(reply(&sent, &good).is_err());
    }
}

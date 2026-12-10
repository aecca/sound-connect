//! Recognizing headsets and picking the driver that speaks to them.

use crate::driver::Driver;
use crate::drivers::bose::{self, BoseDriver};
use crate::drivers::sony::{self, SonyDriver};

/// The control services of supported headsets, in order of preference.
/// Transports look for these among a headset's services to know whether it's
/// supported, then open its [`fixed_channel`] or the channel of its
/// [`channel_service`].
pub const SERVICES: [&str; 3] = [sony::SERVICE, sony::SERVICE_V1, bose::SERVICE];

/// The service whose RFCOMM channel carries the protocol of a headset recognized by `service`.
pub fn channel_service(service: &str) -> &str {
    if service.eq_ignore_ascii_case(bose::SERVICE) { bose::CHANNEL_SERVICE } else { service }
}

/// The RFCOMM channel carrying the protocol of a headset recognized by
/// `service`, when its model keeps it on a channel of its own instead of
/// [`channel_service`]'s, like the QuietComfort Ultra (2nd Gen) models.
/// `product_id` is the one in the headset's Device ID record.
pub fn fixed_channel(service: &str, product_id: u16) -> Option<u8> {
    if service.eq_ignore_ascii_case(bose::SERVICE) { bose::fixed_channel(product_id) } else { None }
}

/// The driver for a headset with this Bluetooth name, given the control
/// service (one of [`SERVICES`]) it offers.
pub fn driver_for(name: &str, service: &str) -> Option<Box<dyn Driver>> {
    let is = |uuid: &str| service.eq_ignore_ascii_case(uuid);
    if is(sony::SERVICE) {
        Some(Box::new(SonyDriver::new(name, sony::Protocol::V2)))
    } else if is(sony::SERVICE_V1) {
        Some(Box::new(SonyDriver::new(name, sony::Protocol::V1)))
    } else if is(bose::SERVICE) {
        Some(Box::new(BoseDriver::new(name)))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Brand;

    #[test]
    fn picks_the_driver_by_service() {
        let sony = driver_for("WH-1000XM5", &sony::SERVICE.to_lowercase()).expect("Sony is supported");
        assert_eq!(sony.device().brand, Brand::Sony);
        let older = driver_for("WH-1000XM4", sony::SERVICE_V1).expect("the WH-1000XM4 is supported");
        assert_eq!(older.device().model, "WH-1000XM4");
        let bose = driver_for("Bose QC35 II", bose::SERVICE).expect("Bose is supported");
        assert_eq!(bose.device().brand, Brand::Bose);
        assert!(driver_for("Speaker", "0000110B-0000-1000-8000-00805F9B34FB").is_none());
    }

    #[test]
    fn opens_bose_over_serial_port_and_sony_over_its_own_service() {
        assert_eq!(channel_service(sony::SERVICE), sony::SERVICE);
        assert_eq!(channel_service(sony::SERVICE_V1), sony::SERVICE_V1);
        assert_eq!(channel_service(&bose::SERVICE.to_lowercase()), "00001101-0000-1000-8000-00805F9B34FB");
    }

    #[test]
    fn opens_the_quietcomfort_ultra_models_on_a_channel_of_their_own() {
        assert_eq!(fixed_channel(&bose::SERVICE.to_lowercase(), 0x4082), Some(2));
        assert_eq!(fixed_channel(bose::SERVICE, 0x4062), Some(2));
        assert_eq!(fixed_channel(bose::SERVICE, 0x4020), None);
        assert_eq!(fixed_channel(bose::SERVICE, 0x4066), None);
        assert_eq!(fixed_channel(sony::SERVICE, 0x4082), None);
    }
}

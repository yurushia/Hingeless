//! The device's readings for the performance overlay. Android only hands
//! them out in Java, so SensorFeed.java sends them here once a second.
use crate::settings::Overlay;
use mido::performance::Row;
#[cfg(target_os = "android")]
use std::sync::Mutex;

/// NaN where the device does not tell.
#[derive(Clone, Copy, Debug)]
struct Reading {
    cpu: f32,
    /// False when `cpu` is only this game's share.
    whole_cpu: bool,
    cpu_temperature: f32,
    gpu: f32,
    gpu_temperature: f32,
    battery: f32,
    battery_temperature: f32,
    /// Negative while the battery charges.
    watts: f32,
}

#[cfg(target_os = "android")]
static FRESH: Mutex<Option<Reading>> = Mutex::new(None);

/// The rows since the last call, if there are new ones.
#[cfg(target_os = "android")]
pub fn take(show: &Overlay) -> Option<Vec<Row>> {
    Some(rows(FRESH.lock().ok()?.take()?, show))
}

fn rows(mut r: Reading, on: &Overlay) -> Vec<Row> {
    // Hidden readings are like those the device does not tell.
    for (show, values) in [
        (on.cpu, [&mut r.cpu, &mut r.cpu_temperature].as_mut_slice()),
        (on.gpu, &mut [&mut r.gpu, &mut r.gpu_temperature]),
        (
            on.battery,
            &mut [&mut r.battery, &mut r.battery_temperature],
        ),
        (on.power, &mut [&mut r.watts]),
    ] {
        if !show {
            values.iter_mut().for_each(|value| **value = f32::NAN);
        }
    }
    if !on.temperature {
        (r.cpu_temperature, r.gpu_temperature, r.battery_temperature) =
            (f32::NAN, f32::NAN, f32::NAN);
    }
    let show = |value: f32, unit: &str| {
        let known = value.is_finite();
        known
            .then(|| format!("{value:.0}{unit}"))
            .unwrap_or_default()
    };
    let power = match r.watts {
        w if w.is_nan() => String::new(),
        w if w < 0. => format!("+{:.1} W", -w),
        w => format!("{w:.1} W"),
    };
    let cpu = if r.whole_cpu { "CPU" } else { "CPU, game only" };
    [
        (cpu, show(r.cpu, "%"), show(r.cpu_temperature, "°C")),
        ("GPU", show(r.gpu, "%"), show(r.gpu_temperature, "°C")),
        (
            "Battery",
            show(r.battery, "%"),
            show(r.battery_temperature, "°C"),
        ),
        (
            if r.watts < 0. {
                "Charging"
            } else {
                "Power use"
            },
            String::new(),
            power,
        ),
    ]
    .into_iter()
    .filter(|(_, value, detail)| !value.is_empty() || !detail.is_empty())
    .map(|(label, value, detail)| Row {
        label,
        value,
        detail,
    })
    .collect()
}

/// `SensorFeed.publish` in Java. It passes only numbers, so neither pointer is used.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "C" fn Java_app_onescreen_SensorFeed_publish(
    _: *mut std::ffi::c_void,
    _: *mut std::ffi::c_void,
    cpu: f32,
    whole_cpu: u8,
    cpu_temperature: f32,
    gpu: f32,
    gpu_temperature: f32,
    battery: f32,
    battery_temperature: f32,
    watts: f32,
) {
    let reading = Reading {
        cpu,
        whole_cpu: whole_cpu != 0,
        cpu_temperature,
        gpu,
        gpu_temperature,
        battery,
        battery_temperature,
        watts,
    };
    // The first processor reading needs two samples. Then say once what this device tells.
    static SAID: std::sync::Once = std::sync::Once::new();
    if cpu.is_finite() {
        SAID.call_once(|| println!("{reading:?}"));
    }
    if let Ok(mut fresh) = FRESH.lock() {
        *fresh = Some(reading);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Reading = Reading {
        cpu: f32::NAN,
        whole_cpu: true,
        cpu_temperature: f32::NAN,
        gpu: f32::NAN,
        gpu_temperature: f32::NAN,
        battery: f32::NAN,
        battery_temperature: f32::NAN,
        watts: f32::NAN,
    };

    fn text(r: Reading) -> Vec<String> {
        rows(r, &Overlay::default())
            .iter()
            .map(|r| format!("{}|{}|{}", r.label, r.value, r.detail))
            .collect()
    }

    #[test]
    fn only_known_readings_get_a_row() {
        assert!(rows(NONE, &Overlay::default()).is_empty());
        let all = Reading {
            cpu: 23.4,
            whole_cpu: true,
            cpu_temperature: 61.,
            gpu: 0.,
            gpu_temperature: 57.6,
            battery: 82.,
            battery_temperature: 31.2,
            watts: 6.44,
        };
        assert_eq!(
            text(all),
            [
                "CPU|23%|61°C",
                "GPU|0%|58°C",
                "Battery|82%|31°C",
                "Power use||6.4 W"
            ]
        );
        let labels = |on: Overlay| rows(all, &on).iter().map(|r| r.label).collect::<Vec<_>>();
        let on = Overlay::default();
        assert_eq!(
            labels(Overlay {
                cpu: false,
                power: false,
                ..on
            }),
            ["GPU", "Battery"]
        );
        assert_eq!(
            labels(Overlay {
                gpu: false,
                battery: false,
                ..on
            }),
            ["CPU", "Power use"]
        );
        let cool = rows(
            all,
            &Overlay {
                temperature: false,
                ..on
            },
        );
        assert!(cool.len() == 4 && cool[..3].iter().all(|r| r.detail.is_empty()));
        let some = Reading {
            cpu: 9.,
            whole_cpu: false,
            gpu_temperature: 50.,
            watts: -12.3,
            ..NONE
        };
        assert_eq!(
            text(some),
            ["CPU, game only|9%|", "GPU||50°C", "Charging||+12.3 W"]
        );
    }
}

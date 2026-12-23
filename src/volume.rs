//! Volume perangkat suara utama. Windows memanggil balik saat berubah.

use windows::core::{implement, Result, GUID, PCWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

/// Dipanggil dari utas milik Windows, jadi harus cepat dan tidak menyentuh UI.
type Changed = fn(level: f32, muted: bool);
type Switched = fn();

#[implement(IAudioEndpointVolumeCallback)]
struct OnVolume(Changed);

impl IAudioEndpointVolumeCallback_Impl for OnVolume_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        if let Some(d) = unsafe { data.as_ref() } {
            (self.0)(d.fMasterVolume, d.bMuted.as_bool());
        }
        Ok(())
    }
}

/// Headset dipasang atau dicabut: perangkat utama berganti.
#[implement(IMMNotificationClient)]
struct OnDevice(Switched);

impl IMMNotificationClient_Impl for OnDevice_Impl {
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            (self.0)();
        }
        Ok(())
    }
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

pub struct Volume {
    devices: IMMDeviceEnumerator,
    on_volume: IAudioEndpointVolumeCallback,
    _on_device: IMMNotificationClient,
    endpoint: Option<IAudioEndpointVolume>,
}

impl Volume {
    pub fn new(changed: Changed, switched: Switched) -> Result<Volume> {
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let on_device: IMMNotificationClient = OnDevice(switched).into();
            devices.RegisterEndpointNotificationCallback(&on_device)?;
            let on_volume = OnVolume(changed).into();
            let mut v = Volume { devices, on_volume, _on_device: on_device, endpoint: None };
            v.rebind();
            Ok(v)
        }
    }

    /// Ikuti perangkat utama yang sekarang; None kalau tidak ada perangkat suara.
    pub fn rebind(&mut self) {
        unsafe {
            if let Some(old) = self.endpoint.take() {
                let _ = old.UnregisterControlChangeNotify(&self.on_volume);
            }
            let bind = || -> Result<IAudioEndpointVolume> {
                let device = self.devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
                let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
                endpoint.RegisterControlChangeNotify(&self.on_volume)?;
                Ok(endpoint)
            };
            self.endpoint = bind().ok();
        }
    }

    pub fn get(&self) -> Option<(f32, bool)> {
        let e = self.endpoint.as_ref()?;
        unsafe { Some((e.GetMasterVolumeLevelScalar().ok()?, e.GetMute().ok()?.as_bool())) }
    }

    pub fn set(&self, level: f32) {
        if let Some(e) = &self.endpoint {
            unsafe {
                let _ = e.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), &GUID::zeroed());
                if level > 0.0 {
                    let _ = e.SetMute(false, &GUID::zeroed());
                }
            }
        }
    }

    pub fn toggle_mute(&self) {
        if let (Some(e), Some((_, muted))) = (&self.endpoint, self.get()) {
            unsafe {
                let _ = e.SetMute(!muted, &GUID::zeroed());
            }
        }
    }
}

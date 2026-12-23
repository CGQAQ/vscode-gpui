//! Plays short sounds with what the system has. Checks play nothing, they
//! only note what a user would hear.
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// Every file is a WAV file with one channel of 16-bit samples.
const HEADER: usize = 44;
const RATE: u32 = 22_050;

#[derive(Clone, Copy)]
pub(super) struct Sound {
    pub name: &'static str,
    pub file: &'static [u8],
}

impl Sound {
    fn samples(&self, volume: f32) -> Vec<i16> {
        let (samples, _) = self.file[HEADER..].as_chunks::<2>();
        let samples = samples.iter().map(|bytes| i16::from_le_bytes(*bytes));
        samples.map(|s| (f32::from(s) * volume) as i16).collect()
    }

    fn time(&self) -> Duration {
        let count = (self.file.len() - HEADER) / 2;
        Duration::from_secs_f64(count as f64 / f64::from(RATE))
    }
}

#[derive(Default)]
pub(super) struct Player {
    /// When each sound is over.
    pub playing: HashMap<&'static str, Instant>,
    #[cfg(any(test, feature = "smoke"))]
    pub heard: Vec<&'static str>,
}

impl Player {
    /// A sound that still plays doesn't start a second time, unless it has to
    /// be heard `again`.
    pub fn play(&mut self, sound: Sound, volume: f32, again: bool) {
        let now = Instant::now();
        let plays = (self.playing.get(sound.name)).is_some_and(|end| *end > now);
        if plays && !again {
            return;
        }
        self.playing.insert(sound.name, now + sound.time());
        if volume == 0. {
            return;
        }
        let samples = sound.samples(volume);
        #[cfg(any(test, feature = "smoke"))]
        {
            assert!(!samples.is_empty());
            self.heard.push(sound.name);
        }
        #[cfg(not(any(test, feature = "smoke")))]
        std::thread::spawn(move || system::play(samples, sound.time()));
    }
}

#[cfg(all(windows, not(any(test, feature = "smoke"))))]
mod system {
    use super::*;
    use ::windows::{Win32::Media::Audio::*, core::PSTR};

    /// Returns when the sound is over. Without a device there is no sound.
    pub fn play(mut samples: Vec<i16>, time: Duration) {
        const SIZE: u32 = size_of::<WAVEHDR>() as u32;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: 2 * RATE,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut out = HWAVEOUT::default();
        let place = Some(&raw mut out);
        // SAFETY: the samples and the header stay where they are until the
        // device has given them back or is reset.
        unsafe {
            if waveOutOpen(place, WAVE_MAPPER, &format, None, None, CALLBACK_NULL) != 0 {
                return;
            }
            let mut header = WAVEHDR {
                lpData: PSTR(samples.as_mut_ptr().cast()),
                dwBufferLength: 2 * samples.len() as u32,
                ..Default::default()
            };
            let header = &raw mut header;
            if waveOutPrepareHeader(out, header, SIZE) == 0 {
                if waveOutWrite(out, header, SIZE) == 0 {
                    std::thread::sleep(time);
                }
                // The device starts a little later than it is told to.
                let end = Instant::now() + Duration::from_secs(1);
                while waveOutUnprepareHeader(out, header, SIZE) == WAVERR_STILLPLAYING {
                    if Instant::now() > end {
                        waveOutReset(out);
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            waveOutClose(out);
        }
    }
}

#[cfg(all(not(windows), not(any(test, feature = "smoke"))))]
mod system {
    use super::*;
    use std::{
        io::{ErrorKind, Write},
        process::{Command, Stdio},
    };

    /// Programs that play a file, the best one first.
    const PROGRAMS: &[&str] = if cfg!(target_os = "macos") {
        &["afplay"]
    } else {
        &["pw-play", "paplay", "aplay"]
    };

    fn header(bytes: u32) -> Vec<u8> {
        let mut header = Vec::with_capacity(HEADER);
        header.extend(b"RIFF");
        header.extend((bytes + 36).to_le_bytes());
        header.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        header.extend(RATE.to_le_bytes());
        header.extend((2 * RATE).to_le_bytes());
        header.extend(b"\x02\0\x10\0data");
        header.extend(bytes.to_le_bytes());
        header
    }

    /// Returns when the sound is over.
    pub fn play(samples: Vec<i16>, _: Duration) {
        let _ = with_program(&samples);
    }

    fn with_program(samples: &[i16]) -> std::io::Result<()> {
        let mut file = tempfile::Builder::new().suffix(".wav").tempfile()?;
        file.write_all(&header(2 * samples.len() as u32))?;
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        file.write_all(&bytes)?;
        file.flush()?;
        for program in PROGRAMS {
            let done = Command::new(program)
                .arg(file.path())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            match done {
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                _ => break,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::signals::table::ROWS;

    #[test]
    fn all_files_have_the_format_that_is_played() {
        for sound in ROWS.iter().map(|row| row.sound) {
            let number = |at: usize| u32::from_le_bytes(*sound.file[at..].first_chunk().unwrap());
            let name = sound.name;
            assert_eq!(&sound.file[..4], b"RIFF", "{name}");
            assert_eq!(&sound.file[8..16], b"WAVEfmt ", "{name}");
            // Plain samples, one channel, 16 bits.
            assert_eq!(number(20), 0x1_0001, "{name}");
            assert_eq!(number(24), RATE, "{name}");
            assert_eq!(number(32), 0x10_0002, "{name}");
            assert_eq!(number(40) as usize, sound.file.len() - HEADER, "{name}");
            let time = sound.time();
            assert!(time > Duration::from_millis(100) && time < Duration::from_secs(2));
        }
    }

    #[test]
    fn a_lower_volume_makes_smaller_samples() {
        let peak = |volume| {
            let samples = ROWS[0].sound.samples(volume);
            samples.iter().map(|s| s.unsigned_abs()).max().unwrap()
        };
        assert!(peak(1.) > 10_000);
        assert!(peak(0.5).abs_diff(peak(1.) / 2) < 2);
        assert_eq!(peak(0.), 0);
    }

    #[test]
    fn a_sound_starts_again_when_it_is_over_or_has_to() {
        let mut player = Player::default();
        let [error, save] = ["error", "save"].map(|name| {
            let row = ROWS.iter().find(|row| row.sound.name == name);
            row.unwrap().sound
        });
        player.play(error, 0.7, false);
        player.play(error, 0.7, false);
        player.play(save, 0.7, false);
        player.play(error, 0.7, true);
        player.play(save, 0., true);
        assert_eq!(player.heard, ["error", "save", "error"]);
        player.playing.insert("error", Instant::now());
        player.play(error, 0.7, false);
        assert_eq!(player.heard.len(), 4);
    }
}

#[derive(Debug,Clone,Copy)]
use crate::pcm::WavPcm;

pub struct PitchShiftConfig { pub gain_db:f32, pub pitch_semitones:f32 }
impl Default for PitchShiftConfig { fn default()->Self {Self{gain_db:0.0,pitch_semitones:0.0}} }

fn resample_interleaved(input:&[f32],channels:usize,target_frames:usize)->Vec<f32>{
    let source_frames=input.len()/channels;
    if source_frames==0||target_frames==0{return Vec::new();}
    let mut out=vec![0.0;target_frames*channels];
    for frame in 0..target_frames {
        let position=frame as f64*source_frames.saturating_sub(1) as f64/target_frames.saturating_sub(1).max(1) as f64;
        let left=position.floor() as usize;let right=(left+1).min(source_frames-1);let frac=(position-left as f64) as f32;
        for channel in 0..channels {out[frame*channels+channel]=input[left*channels+channel]*(1.0-frac)+input[right*channels+channel]*frac;}
    }
    out
}

// WSOLA time-stretch. Correlation searches are performed on the overlap across
// channels, while synthesis remains interleaved and frame-aligned.
fn wsola(input:&[f32],channels:usize,target_frames:usize)->Vec<f32>{
    let source_frames=input.len()/channels;
    if source_frames==0||target_frames==0{return vec![0.0;target_frames*channels];}
    if source_frames<64{return resample_interleaved(input,channels,target_frames);}
    let window=1024usize.min(source_frames.max(64));let overlap=(window/2).max(32);let hop=window-overlap;
    let search=128usize.min(source_frames/4);
    let mut output=vec![0.0f32;target_frames*channels];
    let mut weight=vec![0.0f32;target_frames];
    let mut out_pos=0usize;let mut in_pos=0usize;
    while out_pos<target_frames {
        let available=window.min(target_frames-out_pos);
        let mut chosen=in_pos.min(source_frames.saturating_sub(available));
        if out_pos>0 && available>overlap {
            let expected=chosen;
            let low=expected.saturating_sub(search);
            let high=(expected+search).min(source_frames.saturating_sub(available));
            let mut best=f64::NEG_INFINITY;
            for candidate in low..=high {
                let mut score=0.0f64;
                let count=overlap.min(target_frames-out_pos);
                for f in 0..count {for c in 0..channels {
                    score+=(output[(out_pos+f)*channels+c] as f64)*(input[(candidate+f)*channels+c] as f64);
                }}
                if score>best {best=score;chosen=candidate;}
            }
        }
        for f in 0..available {
            let blend=if out_pos>0&&f<overlap {f as f32/overlap as f32}else{1.0};
            for c in 0..channels {
                let idx=(out_pos+f)*channels+c;
                output[idx]=output[idx]*(1.0-blend)+input[(chosen+f)*channels+c]*blend;
            }
            weight[out_pos+f]=1.0;
        }
        out_pos=out_pos.saturating_add(hop);
        let analysis_hop=(hop as f64*source_frames as f64/target_frames as f64).round() as usize;
        in_pos=chosen.saturating_add(analysis_hop).min(source_frames.saturating_sub(1));
    }
    for frame in 0..target_frames {if weight[frame]==0.0 {let src=(frame as f64*source_frames as f64/target_frames as f64) as usize;for c in 0..channels{output[frame*channels+c]=input[src.min(source_frames-1)*channels+c];}}}
    output
}

/// Apply gain and duration-preserving pitch shift to interleaved signed 16-bit PCM.
/// Pitch is bounded to ±0.55 semitones; no subprocess or encoded WAV round-trip is used.
pub fn apply_pcm_effects_i16(input:&[i16],channels:usize,config:PitchShiftConfig)->Result<Vec<i16>,String>{
    if channels==0{return Err("channel count must be positive".into());}
    if !config.gain_db.is_finite() || !config.pitch_semitones.is_finite(){return Err("audio effect parameters must be finite".into());}
    if input.len()%channels!=0{return Err("PCM sample count is not channel-aligned".into());}
    if input.is_empty(){return Ok(Vec::new());}
    let gain=10.0f32.powf(config.gain_db/20.0);
    let mut samples:Vec<f32>=input.iter().map(|v|f32::from(*v)*gain).collect();
    if samples.iter().any(|v|*v < -32768.0 || *v > 32767.0) {
        return Err("gain would clip PCM samples; reduce gain or normalize input first".into());
    }
    let semitones=config.pitch_semitones.clamp(-0.55,0.55);
    if semitones.abs()>=0.025 {
        let frames=samples.len()/channels;
        let ratio=2.0f64.powf(f64::from(semitones)/12.0);
        let shifted_frames=((frames as f64/ratio).round() as usize).max(1);
        let resampled=resample_interleaved(&samples,channels,shifted_frames);
        samples=wsola(&resampled,channels,frames);
    }
    if samples.iter().any(|v|*v < -32768.0 || *v > 32767.0) {
        return Err("pitch processing would clip PCM samples".into());
    }
    Ok(samples.into_iter().map(|v|v.round() as i16).collect())
}

/// Apply in-process effects to a PCM16 WAV and return a canonical PCM16 WAV.
/// The sample-frame count and stream metadata are preserved.
pub fn apply_wav_effects(payload:&[u8],config:PitchShiftConfig)->Result<Vec<u8>,String>{
    let mut wav=WavPcm::from_wav(payload)?;
    if wav.bits_per_sample!=16{return Err("native effects require signed 16-bit PCM WAV".into());}
    let samples:Vec<i16>=wav.samples.chunks_exact(2)
        .map(|chunk|i16::from_le_bytes([chunk[0],chunk[1]])).collect();
    let processed=apply_pcm_effects_i16(&samples,usize::from(wav.channels),config)?;
    let mut bytes=Vec::with_capacity(processed.len()*2);
    for sample in processed{bytes.extend_from_slice(&sample.to_le_bytes());}
    wav.samples=bytes;
    wav.to_wav()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pitch_shift_preserves_sample_count_and_channel_alignment() {
        let input:Vec<i16>=(0..4800).map(|i|((i as f32*0.07).sin()*12000.0) as i16).collect();
        for pitch in [-0.55,0.0,0.55] {
            let output=apply_pcm_effects_i16(&input,2,PitchShiftConfig{gain_db:0.0,pitch_semitones:pitch}).expect("non-clipping signal");
            assert_eq!(output.len(),input.len());
            assert_eq!(output.len()%2,0);
        }
    }
    #[test]

    #[test]
    fn wav_effects_keep_frame_count_and_reject_clipping() {
        use crate::pcm::WavPcm;
        let samples:Vec<i16>=(0..960).map(|i|((i as f32*0.04).sin()*8000.0) as i16).collect();
        let mut bytes=Vec::new();for sample in &samples{bytes.extend_from_slice(&sample.to_le_bytes());}
        let wav=WavPcm{channels:1,sample_rate:24000,bits_per_sample:16,samples:bytes}.to_wav().expect("wav");
        let output=apply_wav_effects(&wav,PitchShiftConfig{gain_db:0.0,pitch_semitones:0.3}).expect("non-clipping effects");
        let decoded=WavPcm::from_wav(&output).expect("output wav");
        assert_eq!(decoded.samples.len(),wav.len().saturating_sub(44));
        let loud=WavPcm{channels:1,sample_rate:24000,bits_per_sample:16,samples:vec![0xff,0x7f;64]}.to_wav().expect("loud wav");
        assert!(apply_wav_effects(&loud,PitchShiftConfig{gain_db:2.0,pitch_semitones:0.0}).is_err());
    }

    #[test]
    fn gain_clipping_is_reported_instead_of_silently_saturating() {
        let input=vec![i16::MAX;128];
        assert!(apply_pcm_effects_i16(&input,1,PitchShiftConfig{gain_db:1.5,pitch_semitones:0.0}).is_err());
    }
}

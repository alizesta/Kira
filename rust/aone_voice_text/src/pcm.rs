use std::convert::TryInto;

#[derive(Debug,Clone,PartialEq,Eq)]
pub struct WavPcm {
    pub channels:u16,
    pub sample_rate:u32,
    pub bits_per_sample:u16,
    pub samples:Vec<u8>,
}
impl WavPcm {
    pub fn from_wav(bytes:&[u8])->Result<Self,String> {
        if bytes.len()<12 || &bytes[0..4]!=b"RIFF" || &bytes[8..12]!=b"WAVE" { return Err("invalid RIFF/WAVE header".into()); }
        let mut offset=12usize; let mut fmt=None; let mut data=None;
        while offset+8<=bytes.len() {
            let id=&bytes[offset..offset+4];
            let size=u32::from_le_bytes(bytes[offset+4..offset+8].try_into().map_err(|_|"invalid chunk size")?) as usize;
            let start=offset+8; let end=start.checked_add(size).ok_or("chunk size overflow")?;
            if end>bytes.len() { return Err("truncated WAV chunk".into()); }
            if id==b"fmt " {
                if size<16 { return Err("invalid WAV fmt chunk".into()); }
                let format=u16::from_le_bytes(bytes[start..start+2].try_into().map_err(|_|"invalid format")?);
                if format!=1 { return Err("compressed WAV is not supported".into()); }
                let channels=u16::from_le_bytes(bytes[start+2..start+4].try_into().map_err(|_|"invalid channels")?);
                let rate=u32::from_le_bytes(bytes[start+4..start+8].try_into().map_err(|_|"invalid rate")?);
                let bits=u16::from_le_bytes(bytes[start+14..start+16].try_into().map_err(|_|"invalid bit depth")?);
                if channels==0 || rate==0 || !matches!(bits,8|16|24|32) { return Err("unsupported PCM format".into()); }
                fmt=Some((channels,rate,bits));
            } else if id==b"data" { data=Some(bytes[start..end].to_vec()); }
            offset=end+(size&1);
        }
        let (channels,sample_rate,bits_per_sample)=fmt.ok_or("WAV fmt chunk missing")?;
        let samples=data.ok_or("WAV data chunk missing")?;
        let frame_bytes=usize::from(channels)*usize::from(bits_per_sample/8);
        if samples.len()%frame_bytes!=0 { return Err("WAV data is not frame-aligned".into()); }
        Ok(Self{channels,sample_rate,bits_per_sample,samples})
    }
    pub fn to_wav(&self)->Result<Vec<u8>,String> {
        let block=usize::from(self.channels)*usize::from(self.bits_per_sample/8);
        if self.channels==0 || self.sample_rate==0 || !matches!(self.bits_per_sample,8|16|24|32) || block==0 || block>u16::MAX as usize || self.samples.len()%block!=0 { return Err("invalid PCM WAV metadata".into()); }
        let data_len=u32::try_from(self.samples.len()).map_err(|_|"WAV data too large")?;
        let riff_size=data_len.checked_add(36).ok_or("WAV size overflow")?;
        let byte_rate=self.sample_rate.checked_mul(block as u32).ok_or("WAV byte rate overflow")?;
        let mut out=Vec::with_capacity(self.samples.len()+44);
        out.extend_from_slice(b"RIFF");out.extend_from_slice(&riff_size.to_le_bytes());out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");out.extend_from_slice(&16u32.to_le_bytes());out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&self.channels.to_le_bytes());out.extend_from_slice(&self.sample_rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());out.extend_from_slice(&(block as u16).to_le_bytes());
        out.extend_from_slice(&self.bits_per_sample.to_le_bytes());out.extend_from_slice(b"data");out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&self.samples);Ok(out)
    }
}
fn round_ties_even(value:f64)->usize {
    let floor=value.floor();let fraction=value-floor;
    let rounded=if fraction<0.5 {floor} else if fraction>0.5 {floor+1.0} else if (floor as u64)%2==0 {floor} else {floor+1.0};
    rounded.max(0.0) as usize
}
pub fn join_wav_with_pauses(items:&[(Vec<u8>,u32)])->Result<Vec<u8>,String> {
    if items.is_empty(){return Ok(Vec::new());}
    let mut first:Option<WavPcm>=None;let mut samples=Vec::new();
    for (payload,pause_ms) in items {
        let wav=WavPcm::from_wav(payload)?;
        if let Some(spec)=&first {
            if spec.channels!=wav.channels || spec.sample_rate!=wav.sample_rate || spec.bits_per_sample!=wav.bits_per_sample {
                return Err("Piper sentence WAV formats do not match".into());
            }
        } else { first=Some(wav.clone()); }
        samples.extend_from_slice(&wav.samples);
        let frame_bytes=usize::from(wav.channels)*usize::from(wav.bits_per_sample/8);
        let silence_frames=round_ties_even(f64::from(wav.sample_rate)*f64::from(*pause_ms)/1000.0);
        samples.resize(samples.len().saturating_add(silence_frames.saturating_mul(frame_bytes)),0);
    }
    let mut out=first.ok_or("no WAV data")?;out.samples=samples;out.to_wav()
}
pub fn prepend_wav_silence(payload:&[u8],pause_ms:u32)->Result<Vec<u8>,String> {
    if payload.is_empty() || pause_ms==0{return Ok(payload.to_vec());}
    let mut wav=WavPcm::from_wav(payload)?;
    let frame_bytes=usize::from(wav.channels)*usize::from(wav.bits_per_sample/8);
    let frames=round_ties_even(f64::from(wav.sample_rate)*f64::from(pause_ms)/1000.0);
    let mut samples=vec![0;frames.saturating_mul(frame_bytes)];samples.extend_from_slice(&wav.samples);wav.samples=samples;wav.to_wav()
}
pub fn envelope_i16(samples:&[i16],sample_rate:u32)->Vec<f32>{
    if sample_rate==0 || samples.is_empty(){return vec![0.0];}
    let hop=((u64::from(sample_rate)*40)/1000).max(1) as usize;
    let mut values=Vec::new();
    for chunk in samples.chunks(hop){
        let mean=chunk.iter().map(|v|{let f=f32::from(*v)/32768.0;f*f}).sum::<f32>()/hop as f32;
        values.push(mean.sqrt());
    }
    if values.is_empty(){return values;}
    let mut sorted=values.clone();sorted.sort_by(|a,b|a.total_cmp(b));
    let position=(sorted.len()-1) as f32*0.95;
    let lower=position.floor() as usize;let upper=position.ceil() as usize;
    let fraction=position-lower as f32;
    let percentile=sorted[lower]+(sorted[upper]-sorted[lower])*fraction;
    let reference=if percentile>0.0{percentile}else{1.0};
    values.into_iter().map(|v|(v/reference).clamp(0.0,1.0).powf(0.8)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wav_round_trip_and_leading_silence_preserve_format() {
        let source=WavPcm{channels:1,sample_rate:24000,bits_per_sample:16,samples:vec![1,0,2,0,3,0]};
        let encoded=source.to_wav().expect("valid WAV");
        let decoded=WavPcm::from_wav(&encoded).expect("decode WAV");
        assert_eq!(decoded,source);
        let prefixed=prepend_wav_silence(&encoded,10).expect("prepend silence");
        let decoded=WavPcm::from_wav(&prefixed).expect("decode prefixed WAV");
        assert_eq!(decoded.samples.len(),source.samples.len()+480);
        assert_eq!(&decoded.samples[decoded.samples.len()-source.samples.len()..],source.samples.as_slice());
    }
    #[test]
    fn wav_join_rejects_mismatched_formats() {
        let a=WavPcm{channels:1,sample_rate:16000,bits_per_sample:16,samples:vec![0,0]}.to_wav().expect("wav");
        let b=WavPcm{channels:1,sample_rate:24000,bits_per_sample:16,samples:vec![0,0]}.to_wav().expect("wav");
        assert!(join_wav_with_pauses(&[(a,0),(b,0)]).is_err());
    }
}

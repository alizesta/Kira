//! Find visible text on a screenshot with the on-device Windows OCR, so a spot that UI Automation
//! does not list (a game, a picture) is located instead of estimated. The image stays local.

/// A recognized word and its box in image pixels: left, top, right, bottom.
pub struct Word {
    pub text: String,
    pub rect: [f32; 4],
}

/// Case, spacing and the Arabic/Persian letter variants do not matter when matching.
fn fold(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{200c}')
        .map(|c| match c {
            'ي' => 'ی',
            'ك' => 'ک',
            other => other,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// The box around the fewest neighbouring words of one line that contain `target`. A line that
/// matches exactly wins over one that only contains it.
pub fn find_in_lines(lines: &[Vec<Word>], target: &str) -> Option<[f32; 4]> {
    let target = fold(target);
    if target.is_empty() {
        return None;
    }
    let mut best: Option<(bool, [f32; 4])> = None;
    for line in lines {
        let found = (1..=line.len()).find_map(|size| {
            line.windows(size).find(|words| fold(&words.iter().map(|w| w.text.as_str()).collect::<String>()).contains(&target))
        });
        let Some(words) = found else { continue };
        let exact = fold(&words.iter().map(|w| w.text.as_str()).collect::<String>()) == target;
        if best.is_some_and(|(was_exact, _)| was_exact || !exact) {
            continue;
        }
        let rect = words.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, w| {
            [a[0].min(w.rect[0]), a[1].min(w.rect[1]), a[2].max(w.rect[2]), a[3].max(w.rect[3])]
        });
        best = Some((exact, rect));
    }
    best.map(|(_, rect)| rect)
}

/// OCR an encoded image (PNG or JPEG). Returns its lines and its pixel size.
#[cfg(windows)]
pub fn recognize(image: &[u8]) -> Result<(Vec<Vec<Word>>, u32, u32), String> {
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

    let run = || -> windows::core::Result<(Vec<Vec<Word>>, u32, u32)> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(image)?;
        writer.StoreAsync()?.get()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let bitmap = BitmapDecoder::CreateAsync(&stream)?.get()?.GetSoftwareBitmapAsync()?.get()?;
        let (width, height) = (bitmap.PixelWidth()? as u32, bitmap.PixelHeight()? as u32);
        let result = OcrEngine::TryCreateFromUserProfileLanguages()?.RecognizeAsync(&bitmap)?.get()?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            let mut words = Vec::new();
            for word in line.Words()? {
                let r = word.BoundingRect()?;
                words.push(Word { text: word.Text()?.to_string(), rect: [r.X, r.Y, r.X + r.Width, r.Y + r.Height] });
            }
            lines.push(words);
        }
        Ok((lines, width, height))
    };
    run().map_err(|error| format!("Windows OCR failed: {error}"))
}

#[cfg(not(windows))]
pub fn recognize(_image: &[u8]) -> Result<(Vec<Vec<Word>>, u32, u32), String> {
    Err("screen text reading needs Windows".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, left: f32) -> Word {
        Word { text: text.to_owned(), rect: [left, 10.0, left + 8.0, 20.0] }
    }

    #[test]
    fn finds_the_tightest_words_and_prefers_an_exact_line() {
        let lines = vec![
            vec![word("Save", 0.0), word("all", 10.0), word("files", 20.0)],
            vec![word("File", 100.0), word("Save", 110.0), word("As", 120.0)],
            vec![word("save", 200.0)],
        ];
        assert_eq!(find_in_lines(&lines, "save as"), Some([110.0, 10.0, 128.0, 20.0]));
        assert_eq!(find_in_lines(&lines, "Save"), Some([0.0, 10.0, 8.0, 20.0]));
        assert_eq!(find_in_lines(&lines, "print"), None);
    }

    /// Runs where a test image is supplied (CI renders "AOne Settings" with System.Drawing).
    #[cfg(windows)]
    #[test]
    fn reads_a_rendered_image() {
        let Ok(path) = std::env::var("AONE_OCR_TEST_PNG") else { return };
        let (lines, width, height) = recognize(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!((width, height), (600, 200));
        let rect = find_in_lines(&lines, "Settings").expect("word found");
        println!("OCR rect: {rect:?}");
        assert!(rect[0] > 100.0 && rect[2] < 600.0 && rect[1] > 20.0 && rect[3] < 180.0);
    }
}

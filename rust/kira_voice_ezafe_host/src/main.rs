use ort::{session::Session, value::Tensor};
use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    time::Instant,
};
use tokenizers::{Tokenizer, TruncationParams};

const MAX_TOKENS: usize = 512;
const EZAFE: char = '\u{0650}';

type AppResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Debug, Deserialize)]
struct Request {
    text: String,
}

#[derive(Debug, Serialize)]
struct ReadyMessage {
    ready: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    load_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct Reply {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inference_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl Reply {
    fn success(text: String, inference_ms: f64) -> Self {
        Self {
            ok: true,
            text: Some(text),
            inference_ms: Some(inference_ms),
            error: None,
        }
    }

    fn failure(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            text: None,
            inference_ms: None,
            error: Some(error.into()),
        }
    }
}

struct Predictor {
    tokenizer: Tokenizer,
    session: Session,
}

impl Predictor {
    fn load(model_path: &Path, tokenizer_path: &Path) -> AppResult<Self> {
        if !model_path.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("ONNX model file does not exist: {}", model_path.display()),
            )
            .into());
        }
        if !tokenizer_path.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Tokenizer JSON file does not exist: {}", tokenizer_path.display()),
            )
            .into());
        }

        let mut tokenizer = Tokenizer::from_file(tokenizer_path)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: MAX_TOKENS,
                ..TruncationParams::default()
            }))
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error.to_string()))?;

        let session = Session::builder()?
            .with_intra_threads(2)?
            .commit_from_file(model_path)?;

        let required = ["input_ids", "attention_mask"];
        for name in required {
            if !session.inputs.iter().any(|input| input.name == name) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("ONNX model is missing required input: {name}"),
                )
                .into());
            }
        }

        Ok(Self { tokenizer, session })
    }

    fn predict(&mut self, text: &str) -> AppResult<(String, f64)> {
        let start = Instant::now();
        if text.is_empty() || text.trim().is_empty() {
            return Ok((text.to_owned(), 0.0));
        }

        let encoding = self
            .tokenizer
            .encode(text, true)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
        let ids = encoding.get_ids();
        let sequence_len = ids.len();
        if sequence_len == 0 {
            return Ok((text.to_owned(), start.elapsed().as_secs_f64() * 1000.0));
        }

        let ids: Vec<i64> = ids.iter().map(|value| i64::from(*value)).collect();
        let attention: Vec<i64> = encoding
            .get_attention_mask()
            .iter()
            .map(|value| i64::from(*value))
            .collect();
        let type_ids: Vec<i64> = encoding
            .get_type_ids()
            .iter()
            .map(|value| i64::from(*value))
            .collect();

        let mut inputs = Vec::with_capacity(self.session.inputs.len());
        for input in &self.session.inputs {
            let values = match input.name.as_str() {
                "input_ids" => ids.clone(),
                "attention_mask" => attention.clone(),
                "token_type_ids" => type_ids.clone(),
                other => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("Unsupported ONNX input for ezafe model: {other}"),
                    )
                    .into())
                }
            };
            let tensor = Tensor::from_array(([1usize, sequence_len], values.into_boxed_slice()))?
                .upcast();
            inputs.push((input.name.clone(), tensor));
        }

        let outputs = self.session.run(inputs)?;
        let output = outputs.values().next().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "ONNX model returned no output tensor")
        })?;
        let (shape, scores) = output.try_extract_tensor::<f32>()?;
        let dimensions = &**shape;
        if dimensions.len() != 3
            || dimensions[0] != 1
            || dimensions[1] < sequence_len as i64
            || dimensions[2] != 2
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Unexpected ezafe logits shape: {dimensions:?}"),
            )
            .into());
        }
        let required_scores = sequence_len.checked_mul(2).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "Logit tensor size overflow")
        })?;
        if scores.len() < required_scores {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "ONNX logits are shorter than the encoded sequence",
            )
            .into());
        }

        let mut labels = Vec::with_capacity(sequence_len);
        for index in 0..sequence_len {
            let no_ezafe = scores.get(index * 2).copied().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "Missing NO_EZAFE logit")
            })?;
            let needs_ezafe = scores.get(index * 2 + 1).copied().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "Missing NEEDS_EZAFE logit")
            })?;
            labels.push(u8::from(needs_ezafe > no_ezafe));
        }

        let output_text = insert_predicted_marks(text, encoding.get_offsets(), &labels);
        Ok((output_text, start.elapsed().as_secs_f64() * 1000.0))
    }
}

fn is_trailing_punctuation(character: char) -> bool {
    matches!(
        character,
        '،' | '؛'
            | ':'
            | ','
            | '.'
            | '!'
            | '?'
            | '؟'
            | '…'
            | ')'
            | ']'
            | '}'
            | '»'
            | '\\'
            | '"'
            | '\''
    )
}

fn whitespace_word_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut word_start = None;

    for (index, character) in text.char_indices() {
        if character.is_whitespace() {
            if let Some(start) = word_start.take() {
                spans.push((start, index));
            }
        } else if word_start.is_none() {
            word_start = Some(index);
        }
    }

    if let Some(start) = word_start {
        spans.push((start, text.len()));
    }
    spans
}

fn insert_predicted_marks(
    text: &str,
    offsets: &[(usize, usize)],
    predictions: &[u8],
) -> String {
    let mut insertions = Vec::new();
    let covered_end = match offsets
        .iter()
        .filter(|(start, end)| end > start)
        .map(|(_, end)| *end)
        .max()
    {
        Some(end) => end,
        None => 0,
    };

    for (word_start, word_end) in whitespace_word_spans(text) {
        // Do not infer a label for a token cut in the middle of a source word.
        if word_end > covered_end {
            continue;
        }

        let first_token = offsets.iter().enumerate().find_map(|(index, (start, end))| {
            if end > start && *start < word_end && *end > word_start {
                Some(index)
            } else {
                None
            }
        });
        let Some(token_index) = first_token else {
            continue;
        };
        if predictions.get(token_index).copied() != Some(1) {
            continue;
        }

        let mut mark_at = word_end;
        while mark_at > word_start {
            let previous = text[..mark_at].char_indices().next_back();
            let Some((character_start, character)) = previous else {
                break;
            };
            if !is_trailing_punctuation(character) {
                break;
            }
            mark_at = character_start;
        }

        if mark_at <= word_start || text[word_start..mark_at].contains(EZAFE) {
            continue;
        }
        insertions.push(mark_at);
    }

    let mut result = text.to_owned();
    for position in insertions.into_iter().rev() {
        result.insert(position, EZAFE);
    }
    result
}

fn parse_arguments() -> AppResult<(PathBuf, PathBuf)> {
    let mut arguments = std::env::args_os().skip(1);
    let mut model_path: Option<PathBuf> = None;
    let mut tokenizer_path: Option<PathBuf> = None;

    while let Some(argument) = arguments.next() {
        match argument.to_string_lossy().as_ref() {
            "--model" => {
                model_path = arguments.next().map(PathBuf::from);
            }
            "--tokenizer" => {
                tokenizer_path = arguments.next().map(PathBuf::from);
            }
            unknown => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("Unknown worker argument: {unknown}"),
                )
                .into())
            }
        }
    }

    let model_path = model_path.ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "Missing --model path")
    })?;
    let tokenizer_path = tokenizer_path.ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "Missing --tokenizer path")
    })?;
    Ok((model_path, tokenizer_path))
}

fn write_json_line<T: Serialize>(output: &mut impl Write, value: &T) -> AppResult<()> {
    serde_json::to_writer(&mut *output, value)?;
    output.write_all(b"\n")?;
    output.flush()?;
    Ok(())
}

fn run() -> AppResult<()> {
    let (model_path, tokenizer_path) = parse_arguments()?;
    let load_start = Instant::now();
    let mut predictor = Predictor::load(&model_path, &tokenizer_path)?;
    let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;

    let stdout = io::stdout();
    let mut output = stdout.lock();
    write_json_line(
        &mut output,
        &ReadyMessage {
            ready: true,
            load_ms: Some(load_ms),
            error: None,
        },
    )?;

    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = line?;
        let reply = match serde_json::from_str::<Request>(&line) {
            Ok(request) => match predictor.predict(&request.text) {
                Ok((text, inference_ms)) => Reply::success(text, inference_ms),
                Err(error) => Reply::failure(error.to_string()),
            },
            Err(error) => Reply::failure(format!("Invalid worker request: {error}")),
        };
        write_json_line(&mut output, &reply)?;
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        let stdout = io::stdout();
        let mut output = stdout.lock();
        let _ = write_json_line(
            &mut output,
            &ReadyMessage {
                ready: false,
                load_ms: None,
                error: Some(error.to_string()),
            },
        );
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::{insert_predicted_marks, whitespace_word_spans};

    #[test]
    fn marks_the_first_subtoken_and_keeps_attached_punctuation() {
        let text = "کتاب خوب، خانه";
        let offsets = [(0, 8), (9, 17), (18, 26)];
        let predictions = [1, 1, 0];
        assert_eq!(
            insert_predicted_marks(text, &offsets, &predictions),
            "کتابِ خوبِ، خانه"
        );
    }

    #[test]
    fn split_subtokens_use_the_first_subtoken_label() {
        let text = "دانشگاه";
        let offsets = [(0, 6), (6, 14)];
        let predictions = [1, 0];
        assert_eq!(insert_predicted_marks(text, &offsets, &predictions), "دانشگاهِ");
    }

    #[test]
    fn truncation_does_not_modify_a_partially_covered_word() {
        let text = "کتابخانه";
        let offsets = [(0, 3)];
        let predictions = [1];
        assert_eq!(insert_predicted_marks(text, &offsets, &predictions), text);
    }

    #[test]
    fn punctuation_only_words_are_not_modified() {
        let text = "سلام!!!";
        assert_eq!(whitespace_word_spans(text), vec![(0, text.len())]);
        let offsets = [(0, 8)];
        let predictions = [1];
        assert_eq!(insert_predicted_marks(text, &offsets, &predictions), text);
    }
}

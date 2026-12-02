use pyo3::prelude::*;
use crate::{normalize_fa,normalize_persian_tts_text,expand_persian_numbers,clean_for_speech,split_sentences};
#[pyfunction]
fn normalize_fa_py(text:&str)->String { normalize_fa(text) }
#[pyfunction]
fn normalize_persian_tts_text_py(text:&str)->String { normalize_persian_tts_text(text) }
#[pyfunction]
fn expand_persian_numbers_py(text:&str)->String { expand_persian_numbers(text) }
#[pyfunction]
fn clean_for_speech_py(text:&str)->String { clean_for_speech(text) }
#[pyfunction]
fn split_sentences_py(text:&str)->Vec<String> { split_sentences(text) }
#[pymodule]
fn kira_voice_text(module:&Bound<'_,PyModule>)->PyResult<()> {
    module.add_function(wrap_pyfunction!(normalize_fa_py,module)?)?;
    module.add_function(wrap_pyfunction!(normalize_persian_tts_text_py,module)?)?;
    module.add_function(wrap_pyfunction!(expand_persian_numbers_py,module)?)?;
    module.add_function(wrap_pyfunction!(clean_for_speech_py,module)?)?;
    module.add_function(wrap_pyfunction!(split_sentences_py,module)?)?;
    Ok(())
}

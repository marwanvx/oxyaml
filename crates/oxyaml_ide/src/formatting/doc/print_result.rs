use super::PrintError;

/// `PrintResult.write` from Prettier's `document/printer/print-result.js`.
pub(super) fn write(result: &mut String, text: &str) -> Result<(), PrintError> {
    result
        .try_reserve(text.len())
        .map_err(|_| PrintError::OutputTooLarge)?;
    result.push_str(text);
    Ok(())
}

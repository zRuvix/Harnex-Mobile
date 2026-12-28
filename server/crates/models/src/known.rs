//! What is known about models by their name, for endpoints that do not say it themselves.
//! Prices are only filled in where they are published for that endpoint. Everything here is a
//! starting point: the person can change each number in the app.

use crate::{Model, Price};

/// name starts with, context, longest answer, sees pictures
const SIZES: &[(&str, u64, u64, bool)] = &[
    ("claude-haiku-4", 200_000, 64_000, true), ("claude-sonnet-4-5", 200_000, 64_000, true), ("claude-opus-4-5", 200_000, 64_000, true), ("claude-3", 200_000, 8_000, true),
    ("claude", 1_000_000, 128_000, true),
    ("gpt-5", 400_000, 128_000, true), ("gpt-4.1", 1_000_000, 32_000, true), ("gpt-4o", 128_000, 16_000, true), ("gpt-oss", 131_000, 32_000, false), ("o3", 200_000, 100_000, true), ("o4", 200_000, 100_000, true),
    ("gemini", 1_000_000, 64_000, true), ("gemma", 128_000, 8_000, true),
    ("grok-code", 256_000, 32_000, false), ("grok", 256_000, 32_000, true),
    ("deepseek", 128_000, 32_000, false), ("kimi", 256_000, 32_000, false), ("glm", 200_000, 64_000, false), ("minimax", 200_000, 64_000, false),
    ("qwen3-coder", 256_000, 64_000, false), ("qwen", 128_000, 32_000, false), ("devstral", 256_000, 32_000, false), ("mistral", 128_000, 32_000, false), ("codestral", 256_000, 32_000, false), ("llama", 128_000, 16_000, false),
];

/// Dollars for a million tokens at Anthropic's own endpoint: in, out, from the cache.
const CLAUDE: &[(&str, f64, f64, f64)] = &[
    ("claude-fable-5-2", 8.0, 40.0, 0.2), ("claude-fable-5", 10.0, 50.0, 0.25),
    ("claude-opus-5-6", 4.0, 20.0, 0.2), ("claude-opus-5-5", 4.0, 20.0, 0.2), ("claude-opus", 5.0, 25.0, 0.5),
    ("claude-sonnet-5-6", 2.0, 10.0, 0.1), ("claude-sonnet-5-5", 2.0, 10.0, 0.1), ("claude-sonnet-5", 2.0, 10.0, 0.2), ("claude-sonnet-4", 3.0, 15.0, 0.3),
    ("claude-haiku-5-5", 0.1, 0.5, 0.01), ("claude-haiku-4-5", 1.0, 5.0, 0.1),
];

/// Fills in what is still empty.
pub fn fill_in(model: &mut Model, host: &str) {
    let id = model.id.to_lowercase();
    let short = id.rsplit('/').next().unwrap_or(&id);
    let size = SIZES.iter().find(|(start, ..)| short.starts_with(start));
    if model.context == 0 {
        model.context = size.map_or(128_000, |size| size.1);
        model.vision |= size.is_some_and(|size| size.3) || short.contains("vision") || short.contains("-vl");
    }
    if model.output == 0 {
        model.output = size.map_or(16_000, |size| size.2).min(model.context / 3);
    }
    if model.price.is_none() && host.ends_with("api.anthropic.com") {
        model.price = CLAUDE.iter().find(|(start, ..)| short.starts_with(start)).map(|(_, input, output, cached)| Price { input: *input, output: *output, cached: *cached });
    }
}

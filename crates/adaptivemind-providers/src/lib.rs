use adaptivemind_core::config::{ProviderConfig, ProviderKind};
use adaptivemind_core::error::{AdaptiveMindError, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Abstract LLM provider trait used optionally by the Continual Learning Engine.
/// AdaptiveMind works fully offline without any LLM provider configured.
pub trait LlmProvider: Send + Sync {
    fn name(&self) -> &str;
    fn is_enabled(&self) -> bool;
    fn complete(
        &self,
        system_prompt: &str,
        user_prompt: &str,
        max_tokens: u32,
    ) -> Result<LlmResponse>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmResponse {
    pub text: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

/// Abstract embedding provider trait for hybrid semantic retrieval.
pub trait EmbeddingProvider: Send + Sync {
    fn name(&self) -> &str;
    fn dimensions(&self) -> usize;
    fn embed(&self, text: &str) -> Result<Vec<f32>>;
}

/// Default deterministic no-op provider: makes zero network calls and incurs zero token cost.
#[derive(Debug, Default, Clone)]
pub struct NoOpLlmProvider;

impl LlmProvider for NoOpLlmProvider {
    fn name(&self) -> &str {
        "none"
    }

    fn is_enabled(&self) -> bool {
        false
    }

    fn complete(
        &self,
        _system_prompt: &str,
        _user_prompt: &str,
        _max_tokens: u32,
    ) -> Result<LlmResponse> {
        Err(AdaptiveMindError::Provider(
            "LLM provider is disabled; using deterministic learning mode".into(),
        ))
    }
}

/// Fast, zero-download local character/word n-gram hashing embedding provider.
/// Produces normalized fixed-length vectors suitable for offline hybrid similarity scoring
/// without requiring ONNX Runtime or downloading multi-hundred-MB model weights.
#[derive(Debug, Clone)]
pub struct LocalHashEmbeddingProvider {
    dims: usize,
}

impl Default for LocalHashEmbeddingProvider {
    fn default() -> Self {
        Self { dims: 128 }
    }
}

impl LocalHashEmbeddingProvider {
    pub fn new(dims: usize) -> Self {
        Self { dims: dims.max(32) }
    }
}

impl EmbeddingProvider for LocalHashEmbeddingProvider {
    fn name(&self) -> &str {
        "local-hash-ngram"
    }

    fn dimensions(&self) -> usize {
        self.dims
    }

    fn embed(&self, text: &str) -> Result<Vec<f32>> {
        let mut vec = vec![0.0f32; self.dims];
        let lower = text.to_lowercase();
        let tokens: Vec<&str> = lower
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|t| t.len() >= 2)
            .collect();

        for tok in tokens {
            add_hashed(&mut vec, tok.as_bytes(), 1.5);
            let bytes = tok.as_bytes();
            if bytes.len() >= 3 {
                for w in bytes.windows(3) {
                    add_hashed(&mut vec, w, 0.5);
                }
            }
        }

        let norm: f32 = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 0.0 {
            for v in &mut vec {
                *v /= norm;
            }
        }
        Ok(vec)
    }
}

fn add_hashed(vec: &mut [f32], bytes: &[u8], weight: f32) {
    let h = blake3::hash(bytes);
    let b = h.as_bytes();
    let idx = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize % vec.len();
    let sign = if b[4] & 1 == 0 { 1.0 } else { -1.0 };
    vec[idx] += sign * weight;
}

/// Optional Ollama local HTTP provider. Only used when explicitly configured by the user.
pub struct OllamaProvider {
    base_url: String,
    model: String,
    timeout: Duration,
}

impl OllamaProvider {
    pub fn new(base_url: String, model: String, timeout_secs: u64) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            model,
            timeout: Duration::from_secs(timeout_secs.max(1)),
        }
    }
}

impl LlmProvider for OllamaProvider {
    fn name(&self) -> &str {
        "ollama"
    }

    fn is_enabled(&self) -> bool {
        true
    }

    fn complete(
        &self,
        system_prompt: &str,
        user_prompt: &str,
        max_tokens: u32,
    ) -> Result<LlmResponse> {
        let url = format!("{}/api/generate", self.base_url);
        let body = serde_json::json!({
            "model": self.model,
            "system": system_prompt,
            "prompt": user_prompt,
            "stream": false,
            "options": { "num_predict": max_tokens }
        });
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(self.timeout))
            .build()
            .new_agent();
        let resp: serde_json::Value = agent
            .post(&url)
            .send_json(&body)
            .map_err(|e| AdaptiveMindError::Provider(format!("ollama request failed: {e}")))?
            .into_body()
            .read_json()
            .map_err(|e| {
                AdaptiveMindError::Provider(format!("ollama response parse failed: {e}"))
            })?;

        Ok(LlmResponse {
            text: resp["response"].as_str().unwrap_or("").to_string(),
            input_tokens: resp["prompt_eval_count"].as_i64().unwrap_or(0),
            output_tokens: resp["eval_count"].as_i64().unwrap_or(0),
        })
    }
}

/// Optional OpenAI-compatible HTTP provider. Only used when explicitly configured by the user.
pub struct OpenAiCompatibleProvider {
    base_url: String,
    model: String,
    api_key: Option<String>,
    timeout: Duration,
}

impl OpenAiCompatibleProvider {
    pub fn new(
        base_url: String,
        model: String,
        api_key: Option<String>,
        timeout_secs: u64,
    ) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            model,
            api_key,
            timeout: Duration::from_secs(timeout_secs.max(1)),
        }
    }
}

impl LlmProvider for OpenAiCompatibleProvider {
    fn name(&self) -> &str {
        "openai_compatible"
    }

    fn is_enabled(&self) -> bool {
        true
    }

    fn complete(
        &self,
        system_prompt: &str,
        user_prompt: &str,
        max_tokens: u32,
    ) -> Result<LlmResponse> {
        let url = format!("{}/chat/completions", self.base_url);
        let body = serde_json::json!({
            "model": self.model,
            "max_tokens": max_tokens,
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": user_prompt}
            ]
        });
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(self.timeout))
            .build()
            .new_agent();
        let mut req = agent.post(&url);
        if let Some(key) = &self.api_key {
            req = req.header("Authorization", &format!("Bearer {key}"));
        }
        let resp: serde_json::Value = req
            .send_json(&body)
            .map_err(|e| {
                AdaptiveMindError::Provider(format!("openai-compatible request failed: {e}"))
            })?
            .into_body()
            .read_json()
            .map_err(|e| {
                AdaptiveMindError::Provider(format!("openai-compatible response parse failed: {e}"))
            })?;

        let text = resp["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let input_tokens = resp["usage"]["prompt_tokens"].as_i64().unwrap_or(0);
        let output_tokens = resp["usage"]["completion_tokens"].as_i64().unwrap_or(0);
        Ok(LlmResponse {
            text,
            input_tokens,
            output_tokens,
        })
    }
}

pub fn build_llm_provider(cfg: &ProviderConfig) -> Box<dyn LlmProvider> {
    match cfg.kind {
        ProviderKind::None => Box::new(NoOpLlmProvider),
        ProviderKind::Ollama => {
            let base = cfg
                .base_url
                .clone()
                .unwrap_or_else(|| "http://127.0.0.1:11434".to_string());
            let model = cfg
                .model
                .clone()
                .unwrap_or_else(|| "qwen2.5-coder:7b".to_string());
            Box::new(OllamaProvider::new(base, model, cfg.timeout_secs))
        }
        ProviderKind::OpenaiCompatible => {
            let base = cfg
                .base_url
                .clone()
                .unwrap_or_else(|| "http://127.0.0.1:8000/v1".to_string());
            let model = cfg
                .model
                .clone()
                .unwrap_or_else(|| "local-model".to_string());
            let api_key = std::env::var("ADAPTIVEMIND_LLM_API_KEY").ok();
            Box::new(OpenAiCompatibleProvider::new(
                base,
                model,
                api_key,
                cfg.timeout_secs,
            ))
        }
    }
}

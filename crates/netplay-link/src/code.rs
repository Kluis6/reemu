//! Código de conexão do modo manual: [`CODE_PREFIX`] seguido do base64
//! (URL-safe, sem padding) do `bincode` da impressão digital e dos candidatos,
//! os campos de `ToParent::NetplayLocal` na mesma ordem. Cada lado gera o seu e
//! os dois trocam por fora (chat).
//!
//! O texto colado não é confiável: o decode tolera espaço em volta, recusa
//! bytes sobrando depois do conteúdo e lê com teto de `CODE_LIMIT` bytes, para
//! que um comprimento declarado absurdo vire erro e não uma alocação. Os
//! candidatos voltam crus; escolher quais servem (no máximo 16, endereços que
//! parseiam) é de quem conecta.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};

/// Prefixo do código; o número muda se o conteúdo mudar de forma.
pub const CODE_PREFIX: &str = "reemu-np1:";

/// Teto do conteúdo decodificado; um código de verdade tem menos de 1 KB.
const CODE_LIMIT: usize = 64 * 1024;

/// Erro ao ler um código colado.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CodeError {
    #[error("não começa com reemu-np1:")]
    Prefix,
    #[error("base64 inválido")]
    Base64,
    #[error("conteúdo inválido")]
    Payload,
}

/// Conteúdo na ida: emprestado, com a mesma forma em `bincode` que [`Contents`].
#[derive(Serialize)]
struct ContentsRef<'a> {
    fingerprint: &'a str,
    candidates: &'a [String],
}

/// Conteúdo na volta.
#[derive(Deserialize)]
struct Contents {
    fingerprint: String,
    candidates: Vec<String>,
}

/// Monta o código de conexão a partir da impressão digital e dos candidatos.
pub fn encode_code(fingerprint: &str, candidates: &[String]) -> String {
    let contents = ContentsRef {
        fingerprint,
        candidates,
    };
    // Texto e lista de texto num `Vec` não têm como falhar na serialização.
    let bytes =
        bincode::serde::encode_to_vec(&contents, bincode::config::standard()).unwrap_or_default();
    format!("{CODE_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))
}

/// Lê um código de conexão: devolve `(fingerprint, candidates)`.
pub fn decode_code(code: &str) -> Result<(String, Vec<String>), CodeError> {
    let body = code
        .trim()
        .strip_prefix(CODE_PREFIX)
        .ok_or(CodeError::Prefix)?;
    let bytes = URL_SAFE_NO_PAD
        .decode(body)
        .map_err(|_| CodeError::Base64)?;
    let config = bincode::config::standard().with_limit::<CODE_LIMIT>();
    let (contents, read): (Contents, usize) =
        bincode::serde::decode_from_slice(&bytes, config).map_err(|_| CodeError::Payload)?;
    if read != bytes.len() {
        return Err(CodeError::Payload);
    }
    Ok((contents.fingerprint, contents.candidates))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;

    #[test]
    fn connection_code_round_trips() {
        let fingerprint = "0123456789abcdef".repeat(4);
        let candidates = vec![
            "192.168.0.10:40000".to_string(),
            "[2001:db8::1]:40001".to_string(),
        ];
        let code = encode_code(&fingerprint, &candidates);
        let body = code
            .strip_prefix(CODE_PREFIX)
            .expect("começa com o prefixo");
        assert!(
            body.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "base64 URL-safe sem padding: {body}"
        );
        assert_eq!(
            decode_code(&code),
            Ok((fingerprint.clone(), candidates.clone()))
        );
        // Colado do chat com espaço e quebra de linha em volta.
        assert_eq!(
            decode_code(&format!("  {code}\n")),
            Ok((fingerprint, candidates))
        );
    }

    #[test]
    fn connection_code_rejects_garbage() {
        assert_eq!(decode_code("x"), Err(CodeError::Prefix));
        assert_eq!(decode_code("reemu-np1:@@@"), Err(CodeError::Base64));
        assert_eq!(decode_code("reemu-np1:AAAA"), Err(CodeError::Payload));
        // Comprimento de texto declarado de 2^60 bytes (varint 0xFD + u64): erro,
        // nunca uma tentativa de alocar o que o texto colado declara.
        let huge = [0xFD, 0, 0, 0, 0, 0, 0, 0, 0x10];
        let code = format!("{CODE_PREFIX}{}", URL_SAFE_NO_PAD.encode(huge));
        assert_eq!(decode_code(&code), Err(CodeError::Payload));
    }
}

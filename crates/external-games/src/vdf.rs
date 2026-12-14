//! Parser minimalista para arquivos Valve KeyValues (`.vdf` e `.acf`),
//! usado em `libraryfolders.vdf`, `appmanifest_*.acf` e `loginusers.vdf`.
//!
//! Referência oficial da sintaxe textual KeyValues (chaves entre aspas,
//! blocos `{ ... }` e sequências de escape `\"` e `\\`):
//! <https://developer.valvesoftware.com/wiki/KeyValues>.

/// Achata um documento VDF em pares `(caminho, valor)` onde o caminho usa `/`
/// (ex.: `"AppState/appid"`). Dentro de strings com aspas, `\"` e `\\` são
/// desescapados; qualquer outro par com barra invertida é preservado.
pub fn parse_vdf_pairs(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut pending: Option<String> = None;
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    let mut chars = text.chars().peekable();

    while let Some(c) = chars.next() {
        if in_str {
            match c {
                '"' => {
                    in_str = false;
                    tokens.push(std::mem::take(&mut cur));
                }
                '\\' => match chars.peek().copied() {
                    Some('"') => {
                        cur.push('"');
                        chars.next();
                    }
                    Some('\\') => {
                        cur.push('\\');
                        chars.next();
                    }
                    Some(other) => {
                        cur.push('\\');
                        cur.push(other);
                        chars.next();
                    }
                    None => cur.push('\\'),
                },
                _ => cur.push(c),
            }
        } else {
            match c {
                '"' => in_str = true,
                '{' => tokens.push("{".into()),
                '}' => tokens.push("}".into()),
                '/' if chars.peek() == Some(&'/') => {
                    // Comentário de linha `// ...` até o fim da linha.
                    for ch in chars.by_ref() {
                        if ch == '\n' {
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    for token in tokens {
        match token.as_str() {
            "{" => {
                if let Some(k) = pending.take() {
                    stack.push(k);
                }
            }
            "}" => {
                stack.pop();
            }
            _ => match pending.take() {
                None => pending = Some(token),
                Some(k) => {
                    let mut path = stack.clone();
                    path.push(k);
                    out.push((path.join("/"), token));
                }
            },
        }
    }
    out
}

pub fn vdf_get<'a>(pairs: &'a [(String, String)], path: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(path))
        .map(|(_, v)| v.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_appmanifest_acf() {
        let sample = r#"
// Steam appmanifest
"AppState"
{
    "appid"     "1091500"
    "name"      "Cyberpunk 2077"
    "installdir" "Cyberpunk 2077"
}
"#;
        let pairs = parse_vdf_pairs(sample);
        assert_eq!(vdf_get(&pairs, "AppState/appid"), Some("1091500"));
        assert_eq!(vdf_get(&pairs, "AppState/name"), Some("Cyberpunk 2077"));
        assert_eq!(
            vdf_get(&pairs, "AppState/installdir"),
            Some("Cyberpunk 2077")
        );
    }

    #[test]
    fn unescapes_backslashes_and_quotes() {
        let sample = r#"
"libraryfolders"
{
    "0"
    {
        "path" "D:\\SteamLibrary"
    }
}
"#;
        let pairs = parse_vdf_pairs(sample);
        assert_eq!(
            vdf_get(&pairs, "libraryfolders/0/path"),
            Some(r"D:\SteamLibrary")
        );
    }
}

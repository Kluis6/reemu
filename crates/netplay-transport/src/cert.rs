//! Certificado autoassinado por partida, fixado pela impressão digital.
//!
//! Cada lado gera um certificado novo a cada partida e publica a impressão digital dele (o SHA-256
//! do DER em hex minúsculo) no código de conexão. Quem conecta aceita só o certificado com a
//! impressão que recebeu por fora: sem raízes, sem conferir nome nem validade, porque o certificado
//! vive uma partida e a identidade é a impressão. As assinaturas do handshake continuam conferidas
//! pelo provedor aws-lc-rs, o que prova que o outro lado tem a chave daquele certificado.
//!
//! Toda config do rustls sai daqui com o provedor aws-lc-rs explícito e só TLS 1.3: com dois
//! provedores possíveis no grafo, uma config sem provedor explícito entra em pânico.

use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};

use crate::quic::SERVER_NAME;

/// Tamanho da impressão digital: 32 bytes de SHA-256 em hex.
const FINGERPRINT_LEN: usize = 64;
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Falhas ao gerar o certificado ou montar as configs do rustls.
#[derive(Debug, thiserror::Error)]
pub enum CertError {
    #[error("geração do certificado: {0}")]
    Generate(String),
    #[error("tls: {0}")]
    Tls(String),
    /// A impressão recebida não tem 64 dígitos hexadecimais.
    #[error("impressão digital malformada")]
    Fingerprint,
}

/// O certificado da partida, a chave dele e a impressão digital publicada no código de conexão.
#[derive(Debug)]
pub struct MatchCert {
    pub cert: CertificateDer<'static>,
    pub key: PrivateKeyDer<'static>,
    pub fingerprint: String,
}

/// Gera o certificado da partida: ECDSA P-256 autoassinado, SAN `reemu-netplay`.
pub fn generate() -> Result<MatchCert, CertError> {
    let rcgen::CertifiedKey { cert, signing_key } =
        rcgen::generate_simple_self_signed(vec![SERVER_NAME.to_string()])
            .map_err(|erro| CertError::Generate(erro.to_string()))?;
    let cert = cert.der().clone();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(signing_key.serialize_der()));
    let fingerprint = fingerprint_of(cert.as_ref());
    Ok(MatchCert {
        cert,
        key,
        fingerprint,
    })
}

/// SHA-256 do DER do certificado, em hex minúsculo.
pub fn fingerprint_of(cert_der: &[u8]) -> String {
    let mut hex = String::with_capacity(FINGERPRINT_LEN);
    for byte in Sha256::digest(cert_der) {
        hex.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
        hex.push(char::from(HEX_DIGITS[usize::from(byte & 0x0f)]));
    }
    hex
}

/// Config de cliente que aceita só o certificado com `expected_fingerprint`. A impressão vem do
/// código de conexão: espaço nas pontas e maiúsculas são tolerados.
pub fn pinned_client_config(expected_fingerprint: &str) -> Result<rustls::ClientConfig, CertError> {
    let expected = normalize_fingerprint(expected_fingerprint)?;
    let provider = Arc::new(tls_provider());
    let verifier = Arc::new(PinnedFingerprint {
        expected,
        algorithms: provider.signature_verification_algorithms,
    });
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(tls_error)?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(config)
}

/// Config de servidor que apresenta o certificado da partida e não pede certificado de cliente.
pub fn server_config(cert: &MatchCert) -> Result<rustls::ServerConfig, CertError> {
    rustls::ServerConfig::builder_with_provider(Arc::new(tls_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(tls_error)?
        .with_no_client_auth()
        .with_single_cert(vec![cert.cert.clone()], cert.key.clone_key())
        .map_err(tls_error)
}

/// Provedor aws-lc-rs: o `ring::default_provider()` ficou obsoleto no rustls 0.23.48, porque o
/// *ring* não tem troca de chave pós-quântica (notas de versão do rustls).
fn tls_provider() -> CryptoProvider {
    rustls::crypto::aws_lc_rs::default_provider()
}

fn tls_error(erro: rustls::Error) -> CertError {
    CertError::Tls(erro.to_string())
}

/// A impressão do código de conexão sem espaço nas pontas e em minúsculas; [`CertError::Fingerprint`]
/// quando não sobram 64 dígitos hexadecimais.
pub(crate) fn normalize_fingerprint(fingerprint: &str) -> Result<String, CertError> {
    let fingerprint = fingerprint.trim().to_ascii_lowercase();
    if fingerprint.len() == FINGERPRINT_LEN && fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(fingerprint)
    } else {
        Err(CertError::Fingerprint)
    }
}

/// Verificador do cliente: a identidade do servidor é a impressão digital do certificado folha.
/// Não consulta raízes, SAN nem datas.
#[derive(Debug)]
struct PinnedFingerprint {
    /// Impressão esperada, já normalizada para hex minúsculo.
    expected: String,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for PinnedFingerprint {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if fingerprint_of(end_entity.as_ref()) == self.expected {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

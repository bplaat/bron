/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Certificate verification with the Android platform trust manager over JNI.
//!
//! The default `TrustManagerFactory` trust follows the user's CA settings, device policy and the
//! app's Network Security Config, `X509TrustManagerExtensions` adds its per-host rules and the
//! system's certificate blocklist. A stapled OCSP response is checked like the platform TLS stack
//! does. The platform trust manager does not check the hostname, rustls does. The Java VM comes
//! from ndk-context, registered by the activity.

use std::iter;
use std::sync::Arc;

use jni::objects::{Global, JObject, JObjectArray, JString};
use jni::sys::jint;
use jni::vm::JavaVM;
use jni::{Env, JValue, jni_sig, jni_str};
use rustls::client::danger::ServerCertVerifier;
use rustls::client::{WebPkiServerVerifier, verify_server_name};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::server::ParsedCertificate;
use rustls::{CertificateError, Error, RootCertStore};

use crate::utils::{invalid_certificate, server_name_str};

// Android ignores the authentication type, this is the recommended value.
const AUTH_TYPE: &str = "RSA";

#[derive(Debug)]
pub(crate) struct Verifier {
    vm: JavaVM,
    /// The `X509TrustManagerExtensions` of the default trust manager.
    trust_manager: Global<JObject<'static>>,
    /// An X.509 `CertificateFactory`.
    certificate_factory: Global<JObject<'static>>,
    /// The extra roots, tried when the platform does not know the issuer.
    extra_roots: Option<Arc<WebPkiServerVerifier>>,
}

impl Verifier {
    pub(crate) fn new(
        extra_roots: Vec<CertificateDer<'static>>,
        crypto_provider: &Arc<CryptoProvider>,
    ) -> Result<Self, Error> {
        let extra_roots = if extra_roots.is_empty() {
            None
        } else {
            let mut roots = RootCertStore::empty();
            for root in extra_roots {
                roots.add(root)?;
            }
            Some(
                WebPkiServerVerifier::builder_with_provider(
                    Arc::new(roots),
                    crypto_provider.clone(),
                )
                .build()
                .map_err(|error| Error::General(error.to_string()))?,
            )
        };

        // SAFETY: ndk-context holds the Java VM of the process.
        let vm = unsafe { JavaVM::from_raw(ndk_context::android_context().vm().cast()) };
        let (trust_manager, certificate_factory) = vm
            .attach_current_thread(|env| -> jni::errors::Result<_> {
                let factory_class =
                    env.find_class(jni_str!("javax/net/ssl/TrustManagerFactory"))?;
                let algorithm = env
                    .call_static_method(
                        &factory_class,
                        jni_str!("getDefaultAlgorithm"),
                        jni_sig!("()Ljava/lang/String;"),
                        &[],
                    )?
                    .l()?;
                let factory = env
                    .call_static_method(
                        &factory_class,
                        jni_str!("getInstance"),
                        jni_sig!("(Ljava/lang/String;)Ljavax/net/ssl/TrustManagerFactory;"),
                        &[JValue::Object(&algorithm)],
                    )?
                    .l()?;
                // A null KeyStore selects the platform trust.
                env.call_method(
                    &factory,
                    jni_str!("init"),
                    jni_sig!("(Ljava/security/KeyStore;)V"),
                    &[JValue::Object(&JObject::null())],
                )?;
                let managers = env
                    .call_method(
                        &factory,
                        jni_str!("getTrustManagers"),
                        jni_sig!("()[Ljavax/net/ssl/TrustManager;"),
                        &[],
                    )?
                    .l()?;
                // SAFETY: getTrustManagers returns a TrustManager[] in this JNI frame.
                let managers =
                    unsafe { JObjectArray::<JObject>::from_raw(env, managers.into_raw()) };
                // The platform factory returns a single X509TrustManager.
                let manager = managers.get_element(env, 0)?;
                let extensions_class =
                    env.find_class(jni_str!("android/net/http/X509TrustManagerExtensions"))?;
                let extensions = env.new_object(
                    &extensions_class,
                    jni_sig!("(Ljavax/net/ssl/X509TrustManager;)V"),
                    &[JValue::Object(&manager)],
                )?;

                let certificate_factory_class =
                    env.find_class(jni_str!("java/security/cert/CertificateFactory"))?;
                let x509 = env.new_string("X.509")?;
                let certificate_factory = env
                    .call_static_method(
                        &certificate_factory_class,
                        jni_str!("getInstance"),
                        jni_sig!("(Ljava/lang/String;)Ljava/security/cert/CertificateFactory;"),
                        &[JValue::Object(&x509)],
                    )?
                    .l()?;
                Ok((
                    env.new_global_ref(extensions)?,
                    env.new_global_ref(certificate_factory)?,
                ))
            })
            .map_err(|error| Error::General(format!("Android trust manager: {error}")))?;

        Ok(Self {
            vm,
            trust_manager,
            certificate_factory,
            extra_roots,
        })
    }

    pub(crate) fn verify(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<(), Error> {
        verify_server_name(&ParsedCertificate::try_from(end_entity)?, server_name)?;
        let host = server_name_str(server_name);
        let result = self
            .vm
            .attach_current_thread(|env| -> jni::errors::Result<Result<(), Error>> {
                let checked = self
                    .check_server_trusted(env, end_entity, intermediates, &host)
                    .and_then(|chain| self.check_ocsp_response(env, &chain, ocsp_response))
                    .or_else(|error| match error {
                        jni::errors::Error::JavaException => env.exception_catch(),
                        error => Err(error),
                    });
                match checked {
                    Ok(()) => Ok(Ok(())),
                    Err(jni::errors::Error::CaughtJavaException {
                        exception,
                        name,
                        msg,
                    }) => Ok(Err(certificate_error(env, exception.as_obj())?
                        .map_or_else(
                            || invalid_certificate(format!("{name}: {msg}")),
                            Error::InvalidCertificate,
                        ))),
                    Err(error) => Err(error),
                }
            })
            .map_err(|error| Error::General(format!("Android trust manager: {error}")))?;
        match (&result, &self.extra_roots) {
            (
                Err(Error::InvalidCertificate(CertificateError::UnknownIssuer)),
                Some(extra_roots),
            ) => extra_roots
                .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
                .map(|_| ()),
            _ => result,
        }
    }

    /// Check the chain with `X509TrustManagerExtensions.checkServerTrusted`, which also checks the
    /// system's certificate blocklist. Returns the validated chain, ending with the trust anchor.
    fn check_server_trusted<'local>(
        &self,
        env: &mut Env<'local>,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        host: &str,
    ) -> jni::errors::Result<JObject<'local>> {
        let certificate_class = env.find_class(jni_str!("java/security/cert/X509Certificate"))?;
        let array_class = env.find_class(jni_str!("java/lang/reflect/Array"))?;
        let stream_class = env.find_class(jni_str!("java/io/ByteArrayInputStream"))?;

        // An X509Certificate[] with the end-entity certificate first.
        let chain = env
            .call_static_method(
                &array_class,
                jni_str!("newInstance"),
                jni_sig!("(Ljava/lang/Class;I)Ljava/lang/Object;"),
                &[
                    JValue::Object(&certificate_class),
                    JValue::Int((intermediates.len() + 1) as jint),
                ],
            )?
            .l()?;
        // SAFETY: Array.newInstance created an X509Certificate[] in this JNI frame.
        let chain = unsafe { JObjectArray::<JObject>::from_raw(env, chain.into_raw()) };
        for (index, der) in iter::once(end_entity).chain(intermediates).enumerate() {
            let bytes = env.byte_array_from_slice(der)?;
            let stream =
                env.new_object(&stream_class, jni_sig!("([B)V"), &[JValue::Object(&bytes)])?;
            let certificate = env
                .call_method(
                    &self.certificate_factory,
                    jni_str!("generateCertificate"),
                    jni_sig!("(Ljava/io/InputStream;)Ljava/security/cert/Certificate;"),
                    &[JValue::Object(&stream)],
                )?
                .l()?;
            chain.set_element(env, index, &certificate)?;
        }

        let auth_type = env.new_string(AUTH_TYPE)?;
        let host = env.new_string(host)?;
        env.call_method(
            &self.trust_manager,
            jni_str!("checkServerTrusted"),
            jni_sig!(
                "([Ljava/security/cert/X509Certificate;Ljava/lang/String;Ljava/lang/String;)Ljava/util/List;"
            ),
            &[
                JValue::Object(&chain),
                JValue::Object(&auth_type),
                JValue::Object(&host),
            ],
        )?
        .l()
    }

    /// Check the stapled OCSP response of the end-entity certificate like the platform TLS stack
    /// does: the trust manager only checks it when it gets the TLS session, never online.
    fn check_ocsp_response<'local>(
        &self,
        env: &mut Env<'local>,
        chain: &JObject<'_>,
        ocsp_response: &[u8],
    ) -> jni::errors::Result<()> {
        let length = env
            .call_method(chain, jni_str!("size"), jni_sig!("()I"), &[])?
            .i()?;
        // Without a response or an issuer there is nothing to check.
        if ocsp_response.is_empty() || length < 2 {
            return Ok(());
        }
        let get = |env: &mut Env<'local>, index: jint| -> jni::errors::Result<JObject<'local>> {
            env.call_method(
                chain,
                jni_str!("get"),
                jni_sig!("(I)Ljava/lang/Object;"),
                &[JValue::Int(index)],
            )?
            .l()
        };
        let end_entity = get(env, 0)?;
        let issuer = get(env, 1)?;
        let collections = env.find_class(jni_str!("java/util/Collections"))?;

        // A revocation checker for the end-entity certificate with only the stapled response,
        // the platform's options.
        let validator_class = env.find_class(jni_str!("java/security/cert/CertPathValidator"))?;
        let pkix = env.new_string("PKIX")?;
        let validator = env
            .call_static_method(
                &validator_class,
                jni_str!("getInstance"),
                jni_sig!("(Ljava/lang/String;)Ljava/security/cert/CertPathValidator;"),
                &[JValue::Object(&pkix)],
            )?
            .l()?;
        let checker = env
            .call_method(
                &validator,
                jni_str!("getRevocationChecker"),
                jni_sig!("()Ljava/security/cert/CertPathChecker;"),
                &[],
            )?
            .l()?;
        let option_class =
            env.find_class(jni_str!("java/security/cert/PKIXRevocationChecker$Option"))?;
        let option_sig = jni_sig!("Ljava/security/cert/PKIXRevocationChecker$Option;");
        let only_end_entity = env
            .get_static_field(&option_class, jni_str!("ONLY_END_ENTITY"), &option_sig)?
            .l()?;
        let no_fallback = env
            .get_static_field(&option_class, jni_str!("NO_FALLBACK"), &option_sig)?
            .l()?;
        let enum_set_class = env.find_class(jni_str!("java/util/EnumSet"))?;
        let options = env
            .call_static_method(
                &enum_set_class,
                jni_str!("of"),
                jni_sig!("(Ljava/lang/Enum;Ljava/lang/Enum;)Ljava/util/EnumSet;"),
                &[
                    JValue::Object(&only_end_entity),
                    JValue::Object(&no_fallback),
                ],
            )?
            .l()?;
        env.call_method(
            &checker,
            jni_str!("setOptions"),
            jni_sig!("(Ljava/util/Set;)V"),
            &[JValue::Object(&options)],
        )?;
        let response = env.byte_array_from_slice(ocsp_response)?;
        let responses = env
            .call_static_method(
                &collections,
                jni_str!("singletonMap"),
                jni_sig!("(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Map;"),
                &[JValue::Object(&end_entity), JValue::Object(&response)],
            )?
            .l()?;
        env.call_method(
            &checker,
            jni_str!("setOcspResponses"),
            jni_sig!("(Ljava/util/Map;)V"),
            &[JValue::Object(&responses)],
        )?;

        // Validate the end-entity certificate with its validated issuer as trust anchor.
        let anchor_class = env.find_class(jni_str!("java/security/cert/TrustAnchor"))?;
        let anchor = env.new_object(
            &anchor_class,
            jni_sig!("(Ljava/security/cert/X509Certificate;[B)V"),
            &[JValue::Object(&issuer), JValue::Object(&JObject::null())],
        )?;
        let anchors = env
            .call_static_method(
                &collections,
                jni_str!("singleton"),
                jni_sig!("(Ljava/lang/Object;)Ljava/util/Set;"),
                &[JValue::Object(&anchor)],
            )?
            .l()?;
        let parameters_class = env.find_class(jni_str!("java/security/cert/PKIXParameters"))?;
        let parameters = env.new_object(
            &parameters_class,
            jni_sig!("(Ljava/util/Set;)V"),
            &[JValue::Object(&anchors)],
        )?;
        env.call_method(
            &parameters,
            jni_str!("setRevocationEnabled"),
            jni_sig!("(Z)V"),
            &[JValue::Bool(false)],
        )?;
        env.call_method(
            &parameters,
            jni_str!("addCertPathChecker"),
            jni_sig!("(Ljava/security/cert/PKIXCertPathChecker;)V"),
            &[JValue::Object(&checker)],
        )?;
        let certificates = env
            .call_static_method(
                &collections,
                jni_str!("singletonList"),
                jni_sig!("(Ljava/lang/Object;)Ljava/util/List;"),
                &[JValue::Object(&end_entity)],
            )?
            .l()?;
        let path = env
            .call_method(
                &self.certificate_factory,
                jni_str!("generateCertPath"),
                jni_sig!("(Ljava/util/List;)Ljava/security/cert/CertPath;"),
                &[JValue::Object(&certificates)],
            )?
            .l()?;
        env.call_method(
            &validator,
            jni_str!("validate"),
            jni_sig!(
                "(Ljava/security/cert/CertPath;Ljava/security/cert/CertPathParameters;)Ljava/security/cert/CertPathValidatorResult;"
            ),
            &[JValue::Object(&path), JValue::Object(&parameters)],
        )?;
        Ok(())
    }
}

/// Map a Java certificate exception to a rustls certificate error by the exception types and
/// `CertPathValidatorException` reasons in its cause chain, never by message text.
fn certificate_error(
    env: &mut Env<'_>,
    exception: &JObject<'_>,
) -> jni::errors::Result<Option<CertificateError>> {
    // Bounded, a cause chain can be cyclic.
    const MAX_CAUSES: usize = 8;
    let mut cause = None;
    for _ in 0..MAX_CAUSES {
        let current = cause.as_ref().unwrap_or(exception);
        if let Some(error) = cause_error(env, current)? {
            return Ok(Some(error));
        }
        let next = env
            .call_method(
                current,
                jni_str!("getCause"),
                jni_sig!("()Ljava/lang/Throwable;"),
                &[],
            )?
            .l()?;
        if next.is_null() {
            break;
        }
        cause = Some(next);
    }
    Ok(None)
}

/// The rustls certificate error of one exception in a cause chain.
fn cause_error(
    env: &mut Env<'_>,
    exception: &JObject<'_>,
) -> jni::errors::Result<Option<CertificateError>> {
    let exceptions = [
        (
            jni_str!("java/security/cert/CertificateExpiredException"),
            CertificateError::Expired,
        ),
        (
            jni_str!("java/security/cert/CertificateNotYetValidException"),
            CertificateError::NotValidYet,
        ),
        (
            jni_str!("java/security/cert/CertificateRevokedException"),
            CertificateError::Revoked,
        ),
    ];
    for (class, error) in exceptions {
        let class = env.find_class(class)?;
        if env.is_instance_of(exception, &class)? {
            return Ok(Some(error));
        }
    }

    let validator_exception =
        env.find_class(jni_str!("java/security/cert/CertPathValidatorException"))?;
    if !env.is_instance_of(exception, &validator_exception)? {
        return Ok(None);
    }
    let reason = env
        .call_method(
            exception,
            jni_str!("getReason"),
            jni_sig!("()Ljava/security/cert/CertPathValidatorException$Reason;"),
            &[],
        )?
        .l()?;
    // The reasons are BasicReason and PKIXReason enum constants.
    let reason = env
        .call_method(
            &reason,
            jni_str!("toString"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )?
        .l()?;
    // SAFETY: toString returns a String in this JNI frame.
    let reason = unsafe { JString::from_raw(env, reason.into_raw()) }.try_to_string(env)?;
    let index = env
        .call_method(exception, jni_str!("getIndex"), jni_sig!("()I"), &[])?
        .i()?;
    Ok(match reason.as_str() {
        "EXPIRED" => Some(CertificateError::Expired),
        "NOT_YET_VALID" => Some(CertificateError::NotValidYet),
        "REVOKED" => Some(CertificateError::Revoked),
        "INVALID_SIGNATURE" => Some(CertificateError::BadSignature),
        "INVALID_KEY_USAGE" => Some(CertificateError::InvalidPurpose),
        "NO_TRUST_ANCHOR" => Some(CertificateError::UnknownIssuer),
        // The platform trust manager reports a chain without trust anchor without a reason,
        // before any certificate was validated.
        "UNSPECIFIED" if index == -1 => Some(CertificateError::UnknownIssuer),
        _ => None,
    })
}

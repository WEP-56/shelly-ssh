//! AEAD 凭据加密及主密钥封装。随机数来自操作系统，密钥离开作用域时擦除。

use anyhow::{Context, Result, anyhow, ensure};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    ChaCha20Poly1305, KeyInit, Nonce,
    aead::{Aead, OsRng, Payload, rand_core::RngCore},
};
use zeroize::Zeroizing;

pub type MasterKey = Zeroizing<[u8; 32]>;
const NONCE_LEN: usize = 12;

pub fn random_key() -> Result<MasterKey> {
    let mut key = Zeroizing::new([0; 32]);
    OsRng
        .try_fill_bytes(key.as_mut())
        .map_err(|e| anyhow!("系统随机数生成失败: {e}"))?;
    Ok(key)
}

pub fn random_salt() -> Result<[u8; 16]> {
    let mut salt = [0; 16];
    OsRng
        .try_fill_bytes(&mut salt)
        .map_err(|e| anyhow!("系统随机数生成失败: {e}"))?;
    Ok(salt)
}

pub fn derive_key(password: &str, salt: &[u8]) -> Result<MasterKey> {
    ensure!(!password.is_empty(), "主密码不能为空");
    ensure!(salt.len() == 16, "Vault 盐长度无效");
    let mut key = Zeroizing::new([0; 32]);
    // v1 信封固定参数，不能随 argon2 库默认值变化，否则升级会导致无法解锁。
    let params = Params::new(64 * 1024, 3, 1, Some(32)).expect("fixed Argon2 parameters");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|e| anyhow!("主密码密钥派生失败: {e}"))?;
    Ok(key)
}

/// nonce || ciphertext || tag，绑定记录标识与类型，防止跨记录置换密文。
pub fn encrypt(key: &MasterKey, data: &[u8], associated: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0; NONCE_LEN];
    OsRng
        .try_fill_bytes(&mut nonce)
        .map_err(|e| anyhow!("系统随机数生成失败: {e}"))?;
    let cipher = ChaCha20Poly1305::new_from_slice(key.as_ref()).expect("32-byte key");
    let encrypted = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: data,
                aad: associated,
            },
        )
        .map_err(|_| anyhow!("凭据加密失败"))?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&encrypted);
    Ok(out)
}

pub fn decrypt(key: &MasterKey, data: &[u8], associated: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    ensure!(data.len() >= NONCE_LEN + 16, "Vault 密文不完整");
    let cipher = ChaCha20Poly1305::new_from_slice(key.as_ref()).expect("32-byte key");
    cipher
        .decrypt(
            Nonce::from_slice(&data[..NONCE_LEN]),
            Payload {
                msg: &data[NONCE_LEN..],
                aad: associated,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| anyhow!("解锁失败：密码错误或 Vault 数据已损坏"))
}

pub fn key_from_bytes(data: &[u8]) -> Result<MasterKey> {
    Ok(Zeroizing::new(
        data.try_into().context("Vault 主密钥长度无效")?,
    ))
}

#[cfg(windows)]
pub fn dpapi(data: &[u8], protect: bool) -> Result<Zeroizing<Vec<u8>>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    use zeroize::Zeroize;

    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into()?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: DPAPI reads input for this call only and allocates output with LocalAlloc.
    // No machine-wide flag: the envelope belongs to the current Windows account.
    let success = unsafe {
        if protect {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    ensure!(
        success != 0,
        "Windows DPAPI 失败: {}",
        std::io::Error::last_os_error()
    );
    // SAFETY: successful DPAPI returns cbData initialized bytes, owned by this call.
    let result = unsafe {
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        result
    };
    Ok(result)
}

#[cfg(not(windows))]
pub fn dpapi(_data: &[u8], _protect: bool) -> Result<Zeroizing<Vec<u8>>> {
    anyhow::bail!("本机绑定解锁仅适用于 Windows，请设置主密码")
}

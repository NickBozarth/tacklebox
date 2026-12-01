use std::os::unix::fs::MetadataExt;

use async_trait::async_trait;
use serial_test::serial;
use tacklebox_client::crypto::CryptoObject;
use tempfile::{NamedTempFile, tempfile};
use tokio::{fs::File, io::{AsyncReadExt, AsyncWriteExt}, join};


#[derive(Debug)]
enum MockCryptoError {
    Io(tokio::io::Error)
}

impl From<tokio::io::Error> for MockCryptoError {
    fn from(e: tokio::io::Error) -> Self { Self::Io(e) }
}


// Generate a non-repeating, non-cryptographically-secure nonce for testing
// Uses block_idx to produce a order-dependent nonce
fn new_insecure_nonce<const N: usize>(start: u8, step: u8, block_idx: u32) -> [u8; N] {
    let block_idx = block_idx.to_be_bytes();
    std::array::from_fn(|i| {
        if i < 4 {
            block_idx[i]
        } else {
            start.wrapping_add((i as u8).wrapping_mul(step))
        }
    })
}


// A crypto object used for testing so that device is not required to test and it is
//  quite a bit faster.
// NOTE non-cryptographically-secure!!
struct MockCrypto {
    pub start: u8,
    pub step: u8
}

impl MockCrypto {
    fn new(start: u8, step: u8) -> Self {
        Self { start, step }
    }
}

const BLOCK_SIZE: usize = 128;
const NONCE_LEN: usize = 16;

#[async_trait(?Send)]
impl CryptoObject<BLOCK_SIZE, NONCE_LEN> for MockCrypto {
    type Error = MockCryptoError;

    async fn crypto_block(
        &mut self,
        mut block: [u8; BLOCK_SIZE],
        nonce: Option<[u8; NONCE_LEN]>,
        block_idx: u32
    ) ->  Result<([u8; BLOCK_SIZE], [u8; NONCE_LEN]), Self::Error>
    {
        let base_nonce = nonce.unwrap_or(
            new_insecure_nonce(self.start, self.step, block_idx)
        );

        block
            .chunks_exact_mut(NONCE_LEN)
            .map(|c| (c).try_into().unwrap())
            .for_each(|c: &mut [u8; NONCE_LEN]| {
                for (b, n) in c.iter_mut().zip(base_nonce) {
                    *b ^= n;
                }
            });

        Ok((block, base_nonce))
    }
}


#[tokio::test]
async fn mock_crypto_buffer_works() {
    let mut c = MockCrypto::new(1, 1);
    let plaintext = b"some text";
    let (enc, nonce) = c.encrypt_buffer(plaintext).await.unwrap();
    assert!(enc.as_slice() != plaintext);

    let dec = c.decrypt_buffer(&enc, nonce).await.unwrap();
    assert!(dec.as_slice() == plaintext)
}

use tacklebox_core::comms::{consts::{BASE_NONCE_LEN, BLOCK_SIZE}, messages::{Command, Response}};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::comms::{CommunicationError, TokioSerialConnecion};


pub trait CryptoObject<const BS: usize, const NL: usize> {
    type Error: From<tokio::io::Error>;

    // async fn encrypt_block(
    //     &mut self,
    //     block: [u8; BS],
    //     block_idx: u32
    // ) -> Result<(Vec<u8>, [u8; NL]), Self::Error>;

    // async fn decrypt_block(
    //     &mut self,
    //     block: [u8; BS],
    //     nonce: [u8; NL],
    //     block_idx: u32
    // ) -> Result<(Vec<u8>, [u8; NL]), Self::Error>;


    async fn crypto_block(
        &mut self,
        block: [u8; BS],
        nonce: Option<[u8; NL]>,
        block_idx: u32
    ) -> Result<([u8; BS], [u8; NL]), Self::Error>;



    async fn crypto_buffer(
        &mut self,
        buf: &[u8],
        mut nonce: Option<[u8; NL]>
    ) -> Result<(Vec<u8>, [u8; NL]), Self::Error> {
        let mut out = Vec::with_capacity(buf.len());
        let mut block = [0u8; BS];

        for (i, chunk) in buf.chunks(BS).enumerate() {
            block[..chunk.len()].copy_from_slice(chunk);
            block[chunk.len()..].fill(0);

            let (cipher, n) = self.crypto_block(block, nonce, i as u32).await?;

            nonce = Some(n);
            out.extend_from_slice(&cipher[..chunk.len()]);
        }

        Ok((out, nonce.unwrap_or([0u8; NL])))
    }

    async fn encrypt_buffer(
        &mut self,
        buf: &[u8]
    ) -> Result<(Vec<u8>, [u8; NL]), Self::Error> {
        self.crypto_buffer(buf, None).await
    }

    async fn decrypt_buffer(
        &mut self,
        buf: &[u8],
        nonce: [u8; NL]
    ) -> Result<Vec<u8>, Self::Error> {
        self.crypto_buffer(buf, Some(nonce)).await.map(|(b, _)| b)
    }


    async fn read_block(
        input: &mut (dyn AsyncRead + Unpin),
        buf: &mut [u8; BS]
    ) -> Result<usize, Self::Error> {
        let mut filled = 0;
        while filled < BS {
            match input.read(&mut buf[filled..]).await? {
                0 => break,
                n => filled += n,
            }
        }
        Ok(filled)
    }


    async fn crypto_stream(
        &mut self,
        input: &mut (dyn AsyncRead + Unpin),
        output: &mut (dyn AsyncWrite + Unpin),
        mut nonce: Option<[u8; NL]>
    ) -> Result<(), Self::Error> {
        let mut block = [0u8; BS];

        for block_idx in 0u32.. {
            let len = Self::read_block(input, &mut block).await?;
            if len == 0 {
                break;
            }
            block[len..].fill(0);

            let (cipher, block_nonce) = self.crypto_block(block, nonce, block_idx).await?;

            if nonce.is_none() {
                output.write_all(&block_nonce).await?;
                nonce = Some(block_nonce);
            }

            output.write_all(&cipher[..len]).await?;

            if len < BS {
                break;
            }
        }

        output.flush().await?;
        Ok(())
    }

    async fn encrypt_file(
        &mut self,
        input: &mut (dyn AsyncRead + Unpin),
        output: &mut (dyn AsyncWrite + Unpin)
    ) -> Result<(), Self::Error> {
        self.crypto_stream(input, output, None).await
    }

    async fn decrypt_file(
        &mut self,
        input: &mut (dyn AsyncRead + Unpin),
        output: &mut (dyn AsyncWrite + Unpin)
    ) -> Result<(), Self::Error> {
        let mut nonce = [0u8; NL];
        input.read_exact(&mut nonce).await?;
        self.crypto_stream(input, output, Some(nonce)).await
    }
}


impl CryptoObject<BLOCK_SIZE, BASE_NONCE_LEN> for TokioSerialConnecion {
    type Error = CommunicationError;

     async fn crypto_block(
        &mut self,
        block: [u8; BLOCK_SIZE],
        nonce: Option<[u8; BASE_NONCE_LEN]>,
        block_idx: u32
    ) -> Result<([u8; BLOCK_SIZE], [u8; BASE_NONCE_LEN]), Self::Error>
    {
        let resp = self.read_write_mesage(
            Command::AesEncrypt {
                buf: block,
                base_nonce: nonce,
                block_idx
            }
        ).await?;

        match resp {
            Response::AesEncrypt(cipher, n) => Ok((cipher, nonce.unwrap_or(n))),
            Response::CryptoError => Err(CommunicationError::CryptoError),
            v => Err(CommunicationError::IncorrectVariantReceived(
                v,
                &[
                    stringify!(Response::AesEncrypt(_, _)),
                    stringify!(Response::CryptoError)
                ]
            ))
        }
    }
}

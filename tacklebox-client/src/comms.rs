use std::time::Duration;

use tacklebox_core::comms::{consts::{BASE_NONCE_LEN, BLOCK_SIZE, MAX_PACKET_SIZE}, errors::{MessageReaderError, MessageReaderResult, MessageWriterError, MessageWriterResult}, messages::{Command, Response}, reader::{FrameReader, MessageReader}, writer::MessageWriter};
use tokio::{io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt}, stream};
use tokio_serial::SerialStream;
use tokio_stream::StreamExt;
use tokio_util::{bytes::Buf, io::ReaderStream};


pub type CommunicationResult<T> = Result<T, CommunicationError>;
#[derive(Debug)]
pub enum CommunicationError {
    WriteError(MessageWriterError),
    ReadError(MessageReaderError),
    CryptoError,
    IncorrectVariantReceived(Response),
    Io(tokio::io::Error)
}

impl From<MessageWriterError> for CommunicationError {
    fn from(e: MessageWriterError) -> Self { Self::WriteError(e) }
}

impl From<MessageReaderError> for CommunicationError {
    fn from(e: MessageReaderError) -> Self { Self::ReadError(e) }
}

impl From<tokio::io::Error> for CommunicationError {
    fn from(e: tokio::io::Error) -> Self { Self::Io(e) }
}


async fn read_block(
    input: &mut (dyn AsyncRead + Unpin),
    buf: &mut [u8; BLOCK_SIZE]
) -> CommunicationResult<usize> {
    let mut filled = 0;
    while filled < BLOCK_SIZE {
        match input.read(&mut buf[filled..]).await? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}


pub struct TokioSerialConnecion {
    stream: SerialStream,
    frame_reader: FrameReader
}

impl TokioSerialConnecion {
    const BAUD_RATE: u32 = 115_200;

    pub fn new<'a>(dev_path: impl Into<std::borrow::Cow<'a, str>>) -> tokio_serial::Result<Self> {
        let stream = SerialStream::open(
            &tokio_serial::new(dev_path, Self::BAUD_RATE)
                .timeout(Duration::from_millis(200)),
        )?;

        Ok(Self {
            stream,
            frame_reader: FrameReader::new()
        })
    }


    pub async fn crypto_block(
        &mut self,
        block: [u8; BLOCK_SIZE],
        nonce: Option<[u8; BASE_NONCE_LEN]>,
        block_idx: u32
    ) -> CommunicationResult<([u8; BLOCK_SIZE], [u8; BASE_NONCE_LEN])> {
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
            v => Err(CommunicationError::IncorrectVariantReceived(v))
        }
    }


    async fn crypto_buffer(
        &mut self,
        buf: &[u8],
        mut nonce: Option<[u8; BASE_NONCE_LEN]>
    ) -> CommunicationResult<(Vec<u8>, [u8; BASE_NONCE_LEN])> {
        let mut out = Vec::with_capacity(buf.len());
        let mut block = [0u8; BLOCK_SIZE];

        for (i, chunk) in buf.chunks(BLOCK_SIZE).enumerate() {
            block[..chunk.len()].copy_from_slice(chunk);
            block[chunk.len()..].fill(0);

            let (cipher, n) = self.crypto_block(block, nonce, i as u32).await?;

            nonce = Some(n);
            out.extend_from_slice(&cipher[..chunk.len()]);
        }

        Ok((out, nonce.unwrap_or_default()))
    }

    pub async fn encrypt_buffer(
        &mut self,
        buf: &[u8]
    ) -> CommunicationResult<(Vec<u8>, [u8; BASE_NONCE_LEN])> {
        self.crypto_buffer(buf, None).await
    }

    pub async fn decrypt_buffer(
        &mut self,
        buf: &[u8],
        nonce: [u8; BASE_NONCE_LEN]
    ) -> CommunicationResult<Vec<u8>> {
        self.crypto_buffer(buf, Some(nonce)).await.map(|(b, _)| b)
    }


    pub async fn read_write_mesage(&mut self, command: Command) -> CommunicationResult<Response> {
        self.write_message(&command).await?;
        self.read_message()
            .await
            .map_err(CommunicationError::from)
    }


    async fn crypto_stream(
        &mut self,
        input: &mut (dyn AsyncRead + Unpin),
        output: &mut (dyn AsyncWrite + Unpin),
        mut nonce: Option<[u8; BASE_NONCE_LEN]>
    ) -> CommunicationResult<()> {
        let mut block = [0u8; BLOCK_SIZE];

        for block_idx in 0u32.. {
            let len = read_block(input, &mut block).await?;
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

            if len < BLOCK_SIZE {
                break;
            }
        }

        output.flush().await?;
        Ok(())
    }

    pub async fn encrypt_file(
        &mut self,
        input: &mut (dyn AsyncRead + Unpin),
        output: &mut (dyn AsyncWrite + Unpin)
    ) -> CommunicationResult<()> {
        self.crypto_stream(input, output, None).await
    }

    pub async fn decrypt_file(
        &mut self,
        input: &mut (dyn AsyncRead + Unpin),
        output: &mut (dyn AsyncWrite + Unpin)
    ) -> CommunicationResult<()> {
        let mut nonce = [0u8; BASE_NONCE_LEN];
        input.read_exact(&mut nonce).await?;
        self.crypto_stream(input, output, Some(nonce)).await
    }
}

impl MessageWriter<Command> for TokioSerialConnecion {
    async fn write_packet(&mut self, packet_data: &[u8]) -> MessageWriterResult<()> {
        self.stream
            .write(packet_data)
            .await
            .map(|_| ())
            .map_err(|_| MessageWriterError::WriteError)
    }
}

impl MessageReader<Response> for TokioSerialConnecion {
    fn frame_reader(&mut self) -> &mut FrameReader {
        &mut self.frame_reader
    }

    async fn read_packet(&mut self, packet_buf: &mut [u8; MAX_PACKET_SIZE]) -> MessageReaderResult<usize> {
        self.stream
            .read(packet_buf)
            .await
            .map_err(|_| MessageReaderError::ReadError)
    }
}

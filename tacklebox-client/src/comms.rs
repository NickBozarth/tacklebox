use std::time::Duration;

use tacklebox_core::comms::{consts::{BASE_NONCE_LEN, BLOCK_SIZE, MAX_PACKET_SIZE}, errors::{MessageReaderError, MessageReaderResult, MessageWriterError, MessageWriterResult}, messages::{Command, Response}, reader::{FrameReader, MessageReader}, writer::MessageWriter};
use thiserror::Error;
use tokio::{io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt}, stream};
use tokio_serial::SerialStream;
use tokio_stream::StreamExt;
use tokio_util::{bytes::Buf, io::ReaderStream};


pub type CommunicationResult<T> = Result<T, CommunicationError>;
#[derive(Debug, Error)]
pub enum CommunicationError {
    #[error("Write Error: {0:?}")]
    WriteError(MessageWriterError),
    #[error("Read Error: {0:?}")]
    ReadError(MessageReaderError),
    #[error("Error on crypto operation")]
    CryptoError,
    #[error("Incorrect variant recieved: got ({0:?}) expected one of ({1:?})")]
    IncorrectVariantReceived(Response, &'static [&'static str]),
    #[error("Io Error: {0}")]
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

    pub async fn read_write_mesage(&mut self, command: Command) -> CommunicationResult<Response> {
        self.write_message(&command).await?;
        self.read_message()
            .await
            .map_err(CommunicationError::from)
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

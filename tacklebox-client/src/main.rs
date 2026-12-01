use std::{ffi::OsString, os::unix::ffi::{OsStrExt, OsStringExt}};

use clap::Parser;
use tacklebox_core::comms::{consts::BLOCK_SIZE, messages::Command, writer::MessageWriter};
use tokio::{fs::File, io::{self, AsyncReadExt, AsyncWriteExt}};
use tokio_util::io::ReaderStream;

use crate::{args::{Args, CryptoDireciton, ParsedArgs, ParsedArgsType}, comms::TokioSerialConnecion, crypto::CryptoObject};

mod comms;
mod args;
mod crypto;

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let pargs = ParsedArgs::try_from_args(args)
        .await
        .expect("Failed to parse given arguments");

    let mut conn = TokioSerialConnecion::new(pargs.dev_path.to_string_lossy())
        .expect("Failed to open connection to selected device");

    match pargs.ty {
        ParsedArgsType::Message(m) => {
            match pargs.direction {
                CryptoDireciton::Encrypt => {
                    let (enc, nonce) = conn
                        .encrypt_buffer(m.as_bytes())
                        .await
                        .unwrap();

                    let enc = OsString::from_vec(enc);
                    println!("Encrypted buffer: {:?}", enc);
                    let nonce = OsString::from_vec(nonce.into_iter().collect());
                    println!("Buffer nonce: {:?}", nonce);
                },
                CryptoDireciton::Decrypt(nonce) => {
                    let enc = m.into_vec();
                    let nonce = nonce
                        .expect("Expected a nonce to be provided when decrypting a message");
                    let dec = conn.decrypt_buffer(&enc, nonce)
                        .await
                        .unwrap();
                    let dec = OsString::from_vec(dec);
                    println!("Decrypted buffer: {:?}", dec);
                }
            }
        },
        ParsedArgsType::FileToFile(mut input, mut output) => {
            match pargs.direction {
                CryptoDireciton::Encrypt => {
                    conn.encrypt_file(&mut input, &mut output)
                        .await
                        .unwrap();
                }
                CryptoDireciton::Decrypt(None) => {
                    conn.decrypt_file(&mut input, &mut output)
                        .await
                        .unwrap();
                }
                CryptoDireciton::Decrypt(_) => {
                    panic!("Nonce not needed when decrypting a file. It is included in an encrypted file.");
                }
            }
        }
    }
}

//! Agents over the network: a TCP port where each line in is an agent request
//! for the company the server was started for, answered by the running game.
//! Several connections may share the company; each gets its own replies.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

/// One request line and where to send its reply.
pub struct Incoming {
    pub line: String,
    pub reply: Sender<String>,
}

/// Starts listening on 127.0.0.1:`port` (local agents only). Requests arrive on
/// the returned channel, to be handled on the game's thread.
pub fn listen(port: u16) -> std::io::Result<Receiver<Incoming>> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            let Ok(mut writer) = stream.try_clone() else {
                continue;
            };
            let (reply_tx, reply_rx) = mpsc::channel::<String>();
            thread::spawn(move || {
                for line in reply_rx {
                    if writeln!(writer, "{line}")
                        .and_then(|_| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            });
            thread::spawn(move || {
                for line in BufReader::new(stream).lines() {
                    let Ok(line) = line else { break };
                    if line.trim().is_empty() {
                        continue;
                    }
                    let msg = Incoming {
                        line,
                        reply: reply_tx.clone(),
                    };
                    if tx.send(msg).is_err() {
                        break;
                    }
                }
            });
        }
    });
    Ok(rx)
}

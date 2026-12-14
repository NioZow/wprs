// Copyright 2024 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Regression test: wprsc must survive a compositor that temporarily stops
//! reading from its wayland socket.
//!
//! wayland-backend < 0.3.12 used a fixed-size outgoing buffer in its client
//! backend. Once the socket was full (the compositor not reading, e.g. while
//! the screen is locked) and the buffer was full too, the next request failed
//! with E2BIG and the whole connection was poisoned, killing wprsc with
//! "Error trying to flush the wayland display: Argument list too long (os error
//! 7)".

use std::io::ErrorKind;
use std::os::unix::net::UnixStream;

use nix::sys::socket;
use nix::sys::socket::sockopt::RcvBuf;
use nix::sys::socket::sockopt::SndBuf;

use smithay_client_toolkit::reexports::client::Connection;
use smithay_client_toolkit::reexports::client::Dispatch;
use smithay_client_toolkit::reexports::client::QueueHandle;
use smithay_client_toolkit::reexports::client::backend::WaylandError;
use smithay_client_toolkit::reexports::client::protocol::wl_callback::WlCallback;

struct State;

impl Dispatch<WlCallback, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlCallback,
        _: <WlCallback as smithay_client_toolkit::reexports::client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

fn assert_flush_ok_or_would_block(conn: &Connection) {
    match conn.flush() {
        Ok(()) => {},
        Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {},
        Err(e) => panic!("wayland connection broke while the compositor was not reading: {e}"),
    }
}

#[test]
#[cfg_attr(miri, ignore)]
fn requests_are_buffered_while_compositor_is_not_reading() {
    // `_compositor` is never read from, simulating a stalled compositor.
    let (client, compositor) = UnixStream::pair().unwrap();
    // Keep the socket buffers small so that they fill up quickly; creating
    // many objects is slow (object ids are allocated with a linear scan).
    socket::setsockopt(&client, SndBuf, &4096).unwrap();
    socket::setsockopt(&compositor, RcvBuf, &4096).unwrap();
    let conn = Connection::from_socket(client).unwrap();
    let event_queue = conn.new_event_queue::<State>();
    let qh = event_queue.handle();
    let display = conn.display();

    // wl_display.sync is 12 bytes on the wire, so this sends ~96 KiB, far more
    // than the socket buffers plus the old 4 KiB outgoing buffer can hold.
    // Flush periodically, as wprsc's event loop would.
    for _ in 0..64 {
        for _ in 0..128 {
            display.sync(&qh, ());
        }
        assert_flush_ok_or_would_block(&conn);
    }
}

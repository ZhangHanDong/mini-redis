use mini_redis::frame::{Error, Frame};
use std::io::Cursor;

fn assert_protocol_error<T>(result: Result<T, Error>) {
    match result {
        Err(Error::Other(error)) => {
            assert_eq!(error.to_string(), "protocol error; invalid frame format");
        }
        Err(Error::Incomplete) => panic!("expected protocol error, got incomplete"),
        Ok(_) => panic!("expected protocol error, got a parsed frame"),
    }
}

#[test]
fn check_rejects_invalid_negative_bulk_length() {
    // Valid null bulk string in RESP.
    let mut ok = Cursor::new(&b"$-1\r\n"[..]);
    assert!(Frame::check(&mut ok).is_ok());

    // Invalid negative bulk length.
    let mut bad = Cursor::new(&b"$-2\r\n"[..]);
    assert_protocol_error(Frame::check(&mut bad));
}

#[test]
fn check_and_parse_reject_invalid_bulk_terminator() {
    let malformed = &b"$3\r\nabcXY"[..];

    let mut checked = Cursor::new(malformed);
    assert_protocol_error(Frame::check(&mut checked));

    let mut parsed = Cursor::new(malformed);
    assert_protocol_error(Frame::parse(&mut parsed));
}

#[test]
fn check_and_parse_treat_missing_bulk_terminator_as_incomplete() {
    let incomplete = &b"$3\r\nabc\r"[..];

    let mut checked = Cursor::new(incomplete);
    assert!(matches!(Frame::check(&mut checked), Err(Error::Incomplete)));

    let mut parsed = Cursor::new(incomplete);
    assert!(matches!(Frame::parse(&mut parsed), Err(Error::Incomplete)));
}

#[test]
fn bulk_payload_may_contain_crlf() {
    let frame = &b"$4\r\n\r\nXY\r\n"[..];

    let mut checked = Cursor::new(frame);
    Frame::check(&mut checked).expect("embedded CRLF belongs to the bulk payload");
    assert_eq!(checked.position() as usize, frame.len());

    let mut parsed = Cursor::new(frame);
    match Frame::parse(&mut parsed).expect("embedded CRLF belongs to the bulk payload") {
        Frame::Bulk(payload) => {
            assert_eq!(payload.as_ref(), b"\r\nXY");
        }
        other => panic!("expected bulk frame, got {:?}", other),
    }
    assert_eq!(parsed.position() as usize, frame.len());
}

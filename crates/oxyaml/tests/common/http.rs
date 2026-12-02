use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

pub struct HttpServer(TcpListener);

impl HttpServer {
    pub fn bind() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture HTTP server");
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        Self(listener)
    }

    pub fn url(&self, path: &str) -> String {
        format!(
            "http://{}{path}",
            self.0.local_addr().expect("fixture address")
        )
    }

    pub fn request(&self, path: &str) -> TcpStream {
        let stream = self.accept(super::TIMEOUT).expect("fixture HTTP request");
        stream
            .set_read_timeout(Some(super::TIMEOUT))
            .expect("read timeout");
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        reader.read_line(&mut line).expect("HTTP request line");
        assert_eq!(line.trim_end(), format!("GET {path} HTTP/1.1"));
        loop {
            line.clear();
            assert_ne!(reader.read_line(&mut line).expect("HTTP header"), 0);
            if line == "\r\n" {
                break;
            }
        }
        stream
    }

    pub fn accept(&self, timeout: Duration) -> Option<TcpStream> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.0.accept() {
                Ok((stream, _)) => {
                    stream
                        .set_nonblocking(false)
                        .expect("blocking fixture stream");
                    return Some(stream);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("accepting fixture HTTP request: {error}"),
            }
        }
    }
}

pub fn reply(mut stream: TcpStream, body: &str) {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .expect("write fixture HTTP response");
}

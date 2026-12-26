use ocri_core::{TranslateData, TranslateRequest};
use ocri_net::HttpClient;
use ocri_services::translate_instance;
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;

#[test]
fn google_translate_end_to_end_mock_http() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = stream.read(&mut buf);
        let body = r#"[[["你好，世界","hello",null,null,10]],null,"en"]"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(resp.as_bytes()).unwrap();
    });
    let rt = tokio::runtime::Runtime::new().unwrap();
    let result = rt.block_on(async move {
        let client = HttpClient::new().unwrap();
        let cfg = json!({"instanceName":"谷歌翻译","custom_url": format!("http://{}", addr)});
        let req = TranslateRequest {
            text: "hello".into(),
            from: "auto".into(),
            to: "zh_cn".into(),
        };
        translate_instance(&client, "google", &req, &cfg).await
    });
    server.join().unwrap();
    let res = result.expect("mock google request should succeed");
    match res.data {
        TranslateData::Text(s) => assert_eq!(s, "你好，世界"),
        _ => panic!("expected text result"),
    }
}

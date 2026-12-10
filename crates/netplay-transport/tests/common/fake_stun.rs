//! Servidor STUN falso dos testes: roda numa task no loopback, e o teste recebe a falha dele com a
//! mensagem original.

use std::future::Future;
use std::net::SocketAddr;
use std::time::Duration;

use netplay_transport::stun::{
    encode_xor_address, Class, Message, MessageBuilder, ATTR_XOR_MAPPED_ADDRESS, BINDING,
};
use tokio::net::UdpSocket;

/// Roda o servidor falso numa task e o cliente no teste. A task é juntada antes de o teste olhar o
/// resultado do cliente: um assert que falhe lá dentro aparece com a mensagem dele, e não como um
/// `Timeout` do cliente. Um servidor que ainda espera algo que o cliente não mandou é abortado
/// depois de 1 s, e o resultado do cliente conta o que houve.
pub async fn with_fake_server<S, C>(
    servidor: impl FnOnce(UdpSocket) -> S,
    cliente: impl FnOnce(SocketAddr) -> C,
) -> C::Output
where
    S: Future<Output = ()> + Send + 'static,
    C: Future,
{
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let endereco = socket.local_addr().unwrap();
    let mut tarefa = tokio::spawn(servidor(socket));
    let saida = cliente(endereco).await;
    match tokio::time::timeout(Duration::from_secs(1), &mut tarefa).await {
        Ok(Ok(())) => {}
        Ok(Err(erro)) if erro.is_panic() => std::panic::resume_unwind(erro.into_panic()),
        Ok(Err(erro)) => panic!("tarefa do servidor falso: {erro}"),
        Err(_) => tarefa.abort(),
    }
    saida
}

/// Servidor STUN falso que responde um Binding com o endereço de quem perguntou.
pub async fn answer_with_the_origin(servidor: UdpSocket) {
    answer_bindings_with_the_origin(servidor, 1).await;
}

/// Servidor STUN falso que responde `vezes` Binding, cada um com o endereço de quem perguntou.
pub async fn answer_bindings_with_the_origin(servidor: UdpSocket, vezes: usize) {
    let mut buf = [0u8; 64];
    for _ in 0..vezes {
        let (n, origem) = servidor.recv_from(&mut buf).await.unwrap();
        let pedido = Message::parse(&buf[..n]).unwrap();
        assert_eq!((pedido.method, pedido.class), (BINDING, Class::Request));
        let resposta = MessageBuilder::new(BINDING, Class::Success, pedido.txid)
            .attribute(
                ATTR_XOR_MAPPED_ADDRESS,
                &encode_xor_address(origem, pedido.txid),
            )
            .build()
            .unwrap();
        servidor.send_to(&resposta, origem).await.unwrap();
    }
}

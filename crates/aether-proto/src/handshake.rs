use crate::packets::ProtoError;
use snow::{Builder, HandshakeState, StatelessTransportState};

/// Noise_XX_25519_ChaChaPoly_BLAKE2s with an exclusive Aether prologue.
/// Any client/host without the exact Aether prologue & valid static key fails handshake.
const NOISE_PARAMS: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const AETHER_PROLOGUE: &[u8] = b"AETHER_EXCLUSIVE_V1";

pub struct AetherKeypair {
    pub private: Vec<u8>,
    pub public: Vec<u8>,
}

impl AetherKeypair {
    pub fn generate() -> Result<Self, ProtoError> {
        let builder = Builder::new(
            NOISE_PARAMS
                .parse()
                .map_err(|e| ProtoError::Crypto(format!("invalid noise params: {e}")))?,
        );
        let kp = builder
            .generate_keypair()
            .map_err(|e| ProtoError::Crypto(e.to_string()))?;
        Ok(Self {
            private: kp.private,
            public: kp.public,
        })
    }
}

pub struct HandshakeSession {
    state: HandshakeState,
}

impl HandshakeSession {
    pub fn new_initiator(local_keypair: &AetherKeypair) -> Result<Self, ProtoError> {
        let state = Builder::new(
            NOISE_PARAMS
                .parse()
                .map_err(|e| ProtoError::Crypto(format!("{e}")))?,
        )
        .local_private_key(&local_keypair.private)
        .prologue(AETHER_PROLOGUE)
        .build_initiator()
        .map_err(|e| ProtoError::Crypto(e.to_string()))?;
        Ok(Self { state })
    }

    pub fn new_responder(local_keypair: &AetherKeypair) -> Result<Self, ProtoError> {
        let state = Builder::new(
            NOISE_PARAMS
                .parse()
                .map_err(|e| ProtoError::Crypto(format!("{e}")))?,
        )
        .local_private_key(&local_keypair.private)
        .prologue(AETHER_PROLOGUE)
        .build_responder()
        .map_err(|e| ProtoError::Crypto(e.to_string()))?;
        Ok(Self { state })
    }

    pub fn write_message(&mut self, payload: &[u8]) -> Result<Vec<u8>, ProtoError> {
        let mut out = vec![0u8; payload.len() + 128];
        let len = self
            .state
            .write_message(payload, &mut out)
            .map_err(|e| ProtoError::Crypto(e.to_string()))?;
        out.truncate(len);
        Ok(out)
    }

    pub fn read_message(&mut self, msg: &[u8]) -> Result<Vec<u8>, ProtoError> {
        let mut out = vec![0u8; msg.len() + 128];
        let len = self
            .state
            .read_message(msg, &mut out)
            .map_err(|e| ProtoError::Crypto(e.to_string()))?;
        out.truncate(len);
        Ok(out)
    }

    pub fn is_finished(&self) -> bool {
        self.state.is_handshake_finished()
    }

    pub fn into_transport(self) -> Result<(TransportCipher, Vec<u8>), ProtoError> {
        let remote_static = self
            .state
            .get_remote_static()
            .map(|s| s.to_vec())
            .ok_or_else(|| ProtoError::Crypto("missing remote static key".into()))?;
        let transport = self
            .state
            .into_stateless_transport_mode()
            .map_err(|e| ProtoError::Crypto(e.to_string()))?;
        Ok((
            TransportCipher {
                state: transport,
                next_nonce: 0,
            },
            remote_static,
        ))
    }
}

pub struct TransportCipher {
    state: StatelessTransportState,
    next_nonce: u64,
}

impl TransportCipher {
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, ProtoError> {
        let nonce = self.next_nonce;
        self.next_nonce += 1;
        self.encrypt_with_nonce(nonce, plaintext)
    }

    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, ProtoError> {
        let nonce = self.next_nonce;
        self.next_nonce += 1;
        self.decrypt_with_nonce(nonce, ciphertext)
    }

    pub fn encrypt_with_nonce(&self, nonce: u64, plaintext: &[u8]) -> Result<Vec<u8>, ProtoError> {
        let mut out = vec![0u8; plaintext.len() + 32];
        let len = self
            .state
            .write_message(nonce, plaintext, &mut out)
            .map_err(|e| ProtoError::Crypto(e.to_string()))?;
        out.truncate(len);
        Ok(out)
    }

    pub fn decrypt_with_nonce(&self, nonce: u64, ciphertext: &[u8]) -> Result<Vec<u8>, ProtoError> {
        let mut out = vec![0u8; ciphertext.len() + 32];
        let len = self
            .state
            .read_message(nonce, ciphertext, &mut out)
            .map_err(|e| ProtoError::Crypto(e.to_string()))?;
        out.truncate(len);
        Ok(out)
    }
}

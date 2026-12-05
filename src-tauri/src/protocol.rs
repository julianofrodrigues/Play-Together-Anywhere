//! Protocolo binário do controle (celular -> PC), versão 1.
//!
//! Cada pacote tem exatamente 16 bytes, little-endian:
//!
//! | Offset | Tam. | Campo                                                  |
//! |--------|------|--------------------------------------------------------|
//! | 0      | 1    | Versão do protocolo (`0x01`)                           |
//! | 1      | 1    | Flags. Bit 0: manete física. Bit 1: modo D-Input       |
//! | 2      | 2    | Botões (u16, máscara, mesmo layout do XInput)          |
//! | 4      | 1    | LT (0 a 255)                                           |
//! | 5      | 1    | RT (0 a 255)                                           |
//! | 6      | 2    | LX (i16)                                               |
//! | 8      | 2    | LY (i16, positivo = para cima, como no XInput)         |
//! | 10     | 2    | RX (i16)                                               |
//! | 12     | 2    | RY (i16, positivo = para cima)                         |
//! | 14     | 2    | Sequência (u16, só diagnóstico; o WebSocket já ordena) |
//!
//! O mesmo layout está implementado em `controller/controller.js`.
//!
//! A v0.2.1 passou a usar dois bits que antes eram ignorados: o bit 1 das
//! flags (modo D-Input) e o botão Home (0x0400). A versão continua `0x01`,
//! porque um pacote antigo (com esses bits zerados) tem o mesmo significado
//! de antes.

pub const PACKET_LEN: usize = 16;
pub const PROTOCOL_VERSION: u8 = 1;

pub const FLAG_PHYSICAL_GAMEPAD: u8 = 0x01;
/// O celular quer ser visto como controle PlayStation (DualShock 4).
pub const FLAG_DINPUT: u8 = 0x02;
/// Flags conhecidas. As demais são zeradas na decodificação.
pub const FLAGS_VALID: u8 = FLAG_PHYSICAL_GAMEPAD | FLAG_DINPUT;

/// Bits de botão. Os valores são os mesmos do XInput (`XINPUT_GAMEPAD_*`),
/// então a conversão para o controle virtual é direta.
pub mod buttons {
    pub const DPAD_UP: u16 = 0x0001;
    pub const DPAD_DOWN: u16 = 0x0002;
    pub const DPAD_LEFT: u16 = 0x0004;
    pub const DPAD_RIGHT: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    /// "Select" / "Back" / "View".
    pub const SELECT: u16 = 0x0020;
    pub const LS: u16 = 0x0040;
    pub const RS: u16 = 0x0080;
    pub const LB: u16 = 0x0100;
    pub const RB: u16 = 0x0200;
    /// Guide (Xbox) / PS (PlayStation). Abre o overlay da Steam, por exemplo.
    pub const HOME: u16 = 0x0400;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;

    /// Todos os bits aceitos. O bit 0x0800 (sem uso no XInput) é descartado.
    pub const VALID: u16 = DPAD_UP
        | DPAD_DOWN
        | DPAD_LEFT
        | DPAD_RIGHT
        | START
        | SELECT
        | LS
        | RS
        | LB
        | RB
        | HOME
        | A
        | B
        | X
        | Y;
}

/// Estado completo de um controle Xbox.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PadState {
    pub buttons: u16,
    pub lt: u8,
    pub rt: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputPacket {
    pub flags: u8,
    pub state: PadState,
    pub seq: u16,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("pacote com {0} bytes (esperado 16)")]
    Length(usize),
    #[error("versão de protocolo {0} não suportada")]
    Version(u8),
}

fn le_i16(b: &[u8], at: usize) -> i16 {
    i16::from_le_bytes([b[at], b[at + 1]])
}

fn le_u16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

impl InputPacket {
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        if bytes.len() != PACKET_LEN {
            return Err(DecodeError::Length(bytes.len()));
        }
        if bytes[0] != PROTOCOL_VERSION {
            return Err(DecodeError::Version(bytes[0]));
        }
        Ok(InputPacket {
            flags: bytes[1] & FLAGS_VALID,
            state: PadState {
                buttons: le_u16(bytes, 2) & buttons::VALID,
                lt: bytes[4],
                rt: bytes[5],
                lx: le_i16(bytes, 6),
                ly: le_i16(bytes, 8),
                rx: le_i16(bytes, 10),
                ry: le_i16(bytes, 12),
            },
            seq: le_u16(bytes, 14),
        })
    }

    /// Usado pelos testes; o encoder de produção está no controller.js.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn encode(&self) -> [u8; PACKET_LEN] {
        let s = &self.state;
        let mut b = [0u8; PACKET_LEN];
        b[0] = PROTOCOL_VERSION;
        b[1] = self.flags;
        b[2..4].copy_from_slice(&s.buttons.to_le_bytes());
        b[4] = s.lt;
        b[5] = s.rt;
        b[6..8].copy_from_slice(&s.lx.to_le_bytes());
        b[8..10].copy_from_slice(&s.ly.to_le_bytes());
        b[10..12].copy_from_slice(&s.rx.to_le_bytes());
        b[12..14].copy_from_slice(&s.ry.to_le_bytes());
        b[14..16].copy_from_slice(&self.seq.to_le_bytes());
        b
    }

    pub fn is_physical(&self) -> bool {
        self.flags & FLAG_PHYSICAL_GAMEPAD != 0
    }

    pub fn is_dinput(&self) -> bool {
        self.flags & FLAG_DINPUT != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let p = InputPacket {
            flags: FLAG_PHYSICAL_GAMEPAD,
            state: PadState {
                buttons: buttons::A | buttons::LB | buttons::DPAD_LEFT,
                lt: 12,
                rt: 255,
                lx: -32768,
                ly: 32767,
                rx: -1,
                ry: 100,
            },
            seq: 65535,
        };
        let bytes = p.encode();
        assert_eq!(bytes.len(), 16);
        assert_eq!(InputPacket::decode(&bytes).unwrap(), p);
        assert!(p.is_physical());
    }

    #[test]
    fn known_layout() {
        // A + Start, LT=1, RT=2, LX=0x0304, LY=-2, RX=0, RY=0, seq=7
        let bytes = [1, 0, 0x10, 0x10, 1, 2, 0x04, 0x03, 0xFE, 0xFF, 0, 0, 0, 0, 7, 0];
        let p = InputPacket::decode(&bytes).unwrap();
        assert_eq!(p.state.buttons, buttons::A | buttons::START);
        assert_eq!((p.state.lt, p.state.rt), (1, 2));
        assert_eq!(p.state.lx, 0x0304);
        assert_eq!(p.state.ly, -2);
        assert_eq!(p.seq, 7);
    }

    #[test]
    fn rejects_bad_packets() {
        assert_eq!(InputPacket::decode(&[1; 15]), Err(DecodeError::Length(15)));
        assert_eq!(InputPacket::decode(&[1; 17]), Err(DecodeError::Length(17)));
        let mut b = [0u8; 16];
        b[0] = 2;
        assert_eq!(InputPacket::decode(&b), Err(DecodeError::Version(2)));
    }

    #[test]
    fn keeps_home_and_drops_unused_button_bit() {
        let mut b = [0u8; 16];
        b[0] = 1;
        b[2..4].copy_from_slice(&0x0C00u16.to_le_bytes());
        assert_eq!(InputPacket::decode(&b).unwrap().state.buttons, buttons::HOME);
    }

    #[test]
    fn dinput_flag_and_unknown_flags() {
        let mut b = [0u8; 16];
        b[0] = 1;
        b[1] = 0xFF;
        let p = InputPacket::decode(&b).unwrap();
        assert_eq!(p.flags, FLAG_PHYSICAL_GAMEPAD | FLAG_DINPUT);
        assert!(p.is_dinput() && p.is_physical());

        b[1] = 0;
        assert!(!InputPacket::decode(&b).unwrap().is_dinput());
    }

    /// Um pacote da v0.2.0 (sem os bits novos) continua com o mesmo significado.
    #[test]
    fn v020_packet_still_means_the_same() {
        let bytes = [1, 1, 0x00, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let p = InputPacket::decode(&bytes).unwrap();
        assert_eq!(p.state.buttons, buttons::B);
        assert!(p.is_physical() && !p.is_dinput());
    }
}

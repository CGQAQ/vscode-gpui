//! Code pages that no crate here has. The letters are those of bytes from 0x80
//! or, if a page has only 96 of them, from 0xa0. Bytes before are control signs.
//! Bytes without a letter have U+FFFD.
use std::collections::HashMap;

/// The letter that stands for a byte without one.
const NONE: char = '\u{fffd}';

#[derive(Clone, Copy)]
pub(crate) struct Page(&'static str);

pub(super) const LATIN_1: Page = Page(
    "\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿\
     ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞß\
     àáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ",
);
pub(super) const CP437: Page = Page(
    "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒ\
     áíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐\
     └┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀\
     αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}",
);
pub(super) const CP850: Page = Page(
    "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒ\
     áíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐\
     └┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀\
     ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}",
);
pub(super) const CP852: Page = Page(
    "ÇüéâäůćçłëŐőîŹÄĆÉĹĺôöĽľŚśÖÜŤťŁ×č\
     áíóúĄąŽžĘę¬źČş«»░▒▓│┤ÁÂĚŞ╣║╗╝Żż┐\
     └┴┬├─┼Ăă╚╔╩╦╠═╬¤đĐĎËďŇÍÎě┘┌█▄ŢŮ▀\
     ÓßÔŃńňŠšŔÚŕŰýÝţ´\u{ad}˝˛ˇ˘§÷¸°¨˙űŘř■\u{a0}",
);
pub(super) const CP857: Page = Page(
    "ÇüéâäàåçêëèïîıÄÅÉæÆôöòûùİÖÜø£ØŞş\
     áíóúñÑĞğ¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐\
     └┴┬├─┼ãÃ╚╔╩╦╠═╬¤ºªÊËÈ\u{fffd}ÍÎÏ┘┌█▄¦Ì▀\
     ÓßÔÒõÕµ\u{fffd}×ÚÛÙìÿ¯´\u{ad}±\u{fffd}¾¶§÷¸°¨·¹³²■\u{a0}",
);
pub(super) const CP865: Page = Page(
    "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø₧ƒ\
     áíóúñÑªº¿⌐¬½¼¡«¤░▒▓│┤╡╢╖╕╣║╗╝╜╛┐\
     └┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀\
     αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}",
);
pub(super) const CP1125: Page = Page(
    "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ\
     абвгдежзийклмноп░▒▓│┤╡╢╖╕╣║╗╝╜╛┐\
     └┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀\
     рстуфхцчшщъыьэюяЁёҐґЄєІіЇї·√№¤■\u{a0}",
);
pub(super) const ISO_8859_9: Page = Page(
    "\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿\
     ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏĞÑÒÓÔÕÖ×ØÙÚÛÜİŞß\
     àáâãäåæçèéêëìíîïğñòóôõö÷øùúûüışÿ",
);
pub(super) const ISO_8859_11: Page = Page(
    "\u{a0}กขฃคฅฆงจฉชซฌญฎฏฐฑฒณดตถทธนบปผฝพฟ\
     ภมยรฤลฦวศษสหฬอฮฯะัาำิีึืฺุู\u{fffd}\u{fffd}\u{fffd}\u{fffd}฿\
     เแโใไๅๆ็่้๊๋์ํ๎๏๐๑๒๓๔๕๖๗๘๙๚๛\u{fffd}\u{fffd}\u{fffd}\u{fffd}",
);
pub(super) const KOI8_RU: Page = Page(
    "─│┌┐└┘├┤┬┴┼▀▄█▌▐░▒▓⌠■∙√≈≤≥\u{a0}⌡°²·÷\
     ═║╒ёє╔ії╗╘╙╚╛ґў╞╟╠╡ЁЄ╣ІЇ╦╧╨╩╪ҐЎ©\
     юабцдефгхийклмнопярстужвьызшэщчъ\
     ЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ",
);
pub(super) const KOI8_T: Page = Page(
    "қғ‚Ғ„…†‡\u{fffd}‰ҳ‹ҲҷҶ\u{fffd}Қ‘’“”•–—\u{fffd}™\u{fffd}›\u{fffd}\u{fffd}\u{fffd}\u{fffd}\
     \u{fffd}ӯӮё¤ӣ¦§\u{fffd}\u{fffd}\u{fffd}«¬\u{ad}®\u{fffd}°±²Ё\u{fffd}Ӣ¶·\u{fffd}№\u{fffd}»\u{fffd}\u{fffd}\u{fffd}©\
     юабцдефгхийклмнопярстужвьызшэщчъ\
     ЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ",
);

impl Page {
    fn letters(self) -> impl Iterator<Item = (u8, char)> {
        let controls = match self.0.chars().count() {
            96 => 0x80..0xa0,
            _ => 0x80..0x80,
        };
        let first = controls.end;
        let letters = (first..=u8::MAX).zip(self.0.chars());
        controls.map(|byte| (byte, char::from(byte))).chain(letters)
    }

    /// The text for some bytes, with a sign for what is no letter.
    pub(crate) fn text(self, bytes: &[u8]) -> String {
        let mut table = [NONE; 256];
        for byte in 0..0x80 {
            table[usize::from(byte)] = char::from(byte);
        }
        for (byte, letter) in self.letters() {
            table[usize::from(byte)] = letter;
        }
        bytes.iter().map(|&byte| table[usize::from(byte)]).collect()
    }

    /// The text if every byte has a letter.
    pub(super) fn read(self, bytes: &[u8]) -> Option<String> {
        let text = self.text(bytes);
        (!text.contains(NONE)).then_some(text)
    }

    /// The bytes of a text if the page has all of its letters.
    pub(super) fn bytes(self, text: &str) -> Option<Vec<u8>> {
        let known: HashMap<char, u8> = (self.letters())
            .filter(|(_, letter)| *letter != NONE)
            .map(|(byte, letter)| (letter, byte))
            .collect();
        let byte = |c: char| match c.is_ascii() {
            true => u8::try_from(c).ok(),
            false => known.get(&c).copied(),
        };
        text.chars().map(byte).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_has_one_byte() {
        let pages = [
            LATIN_1,
            CP437,
            CP850,
            CP852,
            CP857,
            CP865,
            CP1125,
            ISO_8859_9,
            ISO_8859_11,
            KOI8_RU,
            KOI8_T,
        ];
        for page in pages {
            assert_eq!(page.letters().last().unwrap().0, u8::MAX);
            assert_eq!(page.letters().count(), 128);
            for (byte, letter) in page.letters() {
                let back = page.bytes(&letter.to_string());
                match letter {
                    NONE => assert_eq!((page.read(&[byte]), back), (None, None)),
                    _ => assert_eq!(back.unwrap(), [byte]),
                }
            }
        }
        assert_eq!(CP437.text(b"\x82t\x82 \xe1"), "été ß");
        assert_eq!(CP1125.bytes("Їжак").unwrap(), b"\xf8\xa6\xa0\xaa");
        assert_eq!(ISO_8859_11.text(b"\xa1\x85"), "ก\u{85}");
        assert_eq!(CP850.bytes("猫"), None);
    }
}

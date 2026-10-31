import unittest

from test_generate_target import ROOT, gen, replace_one


class ArgumentPlacementDescriptionTest(unittest.TestCase):
    def test_metadata_views_reject_fields_of_the_wrong_kind(self):
        source = (ROOT / 'targets/aarch64/insts').read_bytes()
        for before, after in [
            (b'placement=arguments', b'placement=dst'),
            (b'incoming_address=dst:slot', b'incoming_address=slot:dst'),
            (b'outgoing_copy=src:slot:size', b'outgoing_copy=src:size:slot'),
        ]:
            with self.subTest(field=before):
                changed = replace_one(source, before, after)
                with self.assertRaises(gen.TargetDescriptionError):
                    gen.validate_instructions(gen.parse_instructions(changed))

    def test_generated_views_preserve_the_record_size(self):
        source = (ROOT / 'targets/aarch64/insts').read_bytes()
        description = gen.parse_instructions(source)
        gen.validate_instructions(description)
        text = gen.render_instructions(description)
        self.assertIn('Some((*src, *slot, *size))', text)
        self.assertIn('Some(arguments.as_slice())', text)
        self.assertIn('Ok(Self::OutgoingCopy { src, slot, size })', text)

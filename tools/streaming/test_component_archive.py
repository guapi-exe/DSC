"""Native packaging regression checks (including hosts without symlink privileges)."""
import os
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch
import zipfile
from component_archive import bundle_archive, normalize, seal_permissions


class RuntimeExport(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.out = Path(temporary.name).resolve()
        self.src = self.out/'sender'
        self.lib = self.src/'lib'
        self.lib.mkdir(parents=True)
        (self.src/'DSC-streaming').write_bytes(b'entry')
        (self.src/'DSC-streaming').chmod(0o755)
        (self.lib/'actual').write_bytes(b'library')
        self.alias = self.src/'alias'
        self.alias.touch()

    def resolve_link(self,target):
        # Exercise the boundary checks even on Windows hosts that disallow symlinks.
        real = Path.resolve
        return patch.object(Path, 'resolve', lambda p, strict=False: real(target if p == self.alias else p, strict=strict))

    def test_internal_links_are_regular_files_and_executable_mode_survives(self):
        with self.resolve_link(self.lib):
            normalize(self.src, self.out/'normalized')
        archive = self.out/'runtime.zip'
        bundle_archive(self.out/'normalized', archive)
        with zipfile.ZipFile(archive) as z:
            self.assertEqual(z.read('alias/actual'), b'library')
            self.assertFalse(any(stat.S_ISLNK(info.external_attr >> 16) for info in z.infolist()))
            if stat.S_IMODE((self.src/'DSC-streaming').stat().st_mode)&0o111:
                self.assertTrue(z.getinfo('DSC-streaming').external_attr >> 16 & 0o111)
        with self.assertRaises(ValueError):
            bundle_archive(self.out/'normalized', archive)

    def test_no_external_or_circular_links(self):
        for target in (self.out, self.src):
            with self.subTest(target=target), self.resolve_link(target), self.assertRaises(ValueError):
                normalize(self.src, self.out/'destination')
            self.assertFalse((self.out/'destination').exists())

    @unittest.skipIf(os.name != 'posix', 'POSIX permission bits')
    def test_release_permissions_do_not_keep_writable_or_privileged_modes(self):
        # Group-owned runner temp directories can propagate SGID to child directories.
        self.lib.chmod(0o2775)
        (self.lib/'actual').chmod(0o666)
        (self.src/'DSC-streaming').chmod(0o777)
        seal_permissions(self.src)
        for path, mode in [(self.lib, 0o755), (self.lib/'actual', 0o644),
                           (self.src/'DSC-streaming', 0o755)]:
            self.assertEqual(stat.S_IMODE(path.stat().st_mode), mode)

    def test_reject_key_material_even_with_safe_alias(self):
        (self.lib/'host.key').write_bytes(b'synthetic')
        with self.assertRaises(ValueError):
            bundle_archive(self.src, self.out/'sender.zip')
        self.assertFalse((self.out/'sender.zip').exists())

package ai.kira.mobile.platform.rust

import java.io.File
import java.nio.file.Files
import java.io.IOException
import org.junit.Assume.assumeNoException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class RustStoragePathPolicyTest {
    @Test
    fun createsScopedDirectoryUnderPrivateRoot() {
        val root = Files.createTempDirectory("kira-rust-root").toFile()
        try {
            val target = File(root, "kira-native/account/device/kira")
            val resolved = RustStoragePathPolicy.resolve(root, target)
            assertTrue(resolved.isDirectory)
            assertTrue(resolved.toPath().startsWith(root.canonicalFile.toPath()))
            assertEquals(target.canonicalFile, resolved)
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun rejectsDirectoryOutsidePrivateRoot() {
        val root = Files.createTempDirectory("kira-rust-root").toFile()
        val outside = Files.createTempDirectory("kira-rust-outside").toFile()
        try {
            assertThrows(IllegalArgumentException::class.java) {
                RustStoragePathPolicy.resolve(root, File(outside, "kira"))
            }
        } finally {
            root.deleteRecursively()
            outside.deleteRecursively()
        }
    }

    @Test
    fun rejectsThePrivateRootItselfAsCharacterStorage() {
        val root = Files.createTempDirectory("kira-rust-root").toFile()
        try {
            assertThrows(IllegalArgumentException::class.java) {
                RustStoragePathPolicy.resolve(root, root)
            }
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun rejectsSymlinkedStorageSegments() {
        val root = Files.createTempDirectory("kira-rust-root").toFile()
        val outside = Files.createTempDirectory("kira-rust-outside").toFile()
        try {
            val link = File(root, "kira-native")
            try {
                Files.createSymbolicLink(link.toPath(), outside.toPath())
            } catch (error: IOException) {
                assumeNoException(error)
            } catch (error: UnsupportedOperationException) {
                assumeNoException(error)
            } catch (error: SecurityException) {
                assumeNoException(error)
            }
            assertThrows(IllegalArgumentException::class.java) {
                RustStoragePathPolicy.resolve(root, File(link, "account/device/kira"))
            }
        } finally {
            root.deleteRecursively()
            outside.deleteRecursively()
        }
    }
}

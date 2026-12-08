package org.jichobot.android.core

import java.io.File
import java.security.MessageDigest

/**
 * Append-only decision log. The hash of a line is SHA-256 of the previous hash
 * and the canonical JSON of that decision. The command is not stored.
 * A failure to write does not stop the decision.
 */
class AuditChain(private val file: File) {
    fun append(source: String, approvalId: String, decision: String, atMs: Long): Boolean {
        val word = when (decision) {
            "allow", "always" -> "allow"
            "deny" -> "deny"
            else -> return false
        }
        if (source != "phone" && source != "island") return false
        if (!valid(approvalId)) return false
        val existing = if (file.exists()) file.readText() else ""
        if (existing.length > MAX) return false
        val prev = previous(existing) ?: return false
        val canonical = """{"approval_id":"$approvalId","at_ms":$atMs,"decision":"$word","source":"$source"}"""
        val hash = hex(sha256(prev + canonical.toByteArray(Charsets.UTF_8)))
        val line = """{"approval_id":"$approvalId","at_ms":$atMs,"decision":"$word","hash":"$hash","prev":"${hex(prev)}","source":"$source"}"""
        file.parentFile?.mkdirs()
        file.appendText(line + "\n")
        return true
    }

    fun verify(text: String = if (file.exists()) file.readText() else ""): Int? {
        var prev = ByteArray(32)
        var count = 0
        val raw = text.split('\n')
        raw.forEachIndexed { index, line ->
            if (line.isEmpty()) {
                if (index + 1 != raw.size) return null
                return@forEachIndexed
            }
            val row = parse(line) ?: return null
            if (row.decision != "allow" && row.decision != "deny") return null
            if (row.source != "phone" && row.source != "island") return null
            if (!valid(row.approvalId)) return null
            val statedPrev = unhex(row.prev) ?: return null
            if (!statedPrev.contentEquals(prev)) return null
            val canonical = """{"approval_id":"${row.approvalId}","at_ms":${row.atMs},"decision":"${row.decision}","source":"${row.source}"}"""
            val hash = sha256(prev + canonical.toByteArray(Charsets.UTF_8))
            val stated = unhex(row.hash) ?: return null
            if (!stated.contentEquals(hash)) return null
            prev = hash
            count += 1
        }
        return count
    }

    private data class Row(val approvalId: String, val atMs: Long, val decision: String, val hash: String, val prev: String, val source: String)

    private fun parse(line: String): Row? {
        fun field(name: String): String? {
            val key = "\"$name\":"
            val start = line.indexOf(key)
            if (start < 0) return null
            val from = start + key.length
            if (line.getOrNull(from) == '"') {
                val end = line.indexOf('"', from + 1)
                if (end < 0) return null
                return line.substring(from + 1, end)
            }
            val end = line.indexOfAny(charArrayOf(',', '}'), from)
            if (end < 0) return null
            return line.substring(from, end)
        }
        val at = field("at_ms")?.toLongOrNull() ?: return null
        return Row(field("approval_id") ?: return null, at, field("decision") ?: return null, field("hash") ?: return null, field("prev") ?: return null, field("source") ?: return null)
    }

    /** An empty file starts at the zero hash. A last line that is not a decision stops the chain. */
    private fun previous(text: String): ByteArray? {
        val last = text.split('\n').lastOrNull { it.isNotEmpty() } ?: return ByteArray(32)
        return parse(last)?.hash?.let(::unhex)
    }

    private fun valid(id: String): Boolean =
        id.length in 1..200 && id.all { it.isLetterOrDigit() || it == '.' || it == '_' || it == '-' }

    private fun sha256(bytes: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(bytes)

    private fun hex(bytes: ByteArray) = bytes.joinToString("") { "%02x".format(it) }

    private fun unhex(text: String): ByteArray? {
        if (text.length != 64) return null
        return runCatching { ByteArray(32) { text.substring(it * 2, it * 2 + 2).toInt(16).toByte() } }.getOrNull()
    }

    companion object {
        private const val MAX = 2_000_000
    }
}

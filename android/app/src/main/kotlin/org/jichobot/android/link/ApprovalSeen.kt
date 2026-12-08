package org.jichobot.android.link

/** Bounded in-memory deduplication for push and live-link copies of one approval. */
class ApprovalSeen(private val capacity: Int = 128) {
    private val ids = LinkedHashSet<String>()
    @Synchronized fun markIfNew(id: String): Boolean {
        if (id.isBlank() || id in ids) return false
        ids.add(id)
        while (ids.size > capacity) ids.remove(ids.first())
        return true
    }
    @Synchronized fun remove(id: String) { ids.remove(id) }
}

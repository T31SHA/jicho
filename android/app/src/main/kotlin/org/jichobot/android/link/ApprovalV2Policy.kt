package org.jichobot.android.link

/** Pure choices shared by the in-app approval flow and its tests. */
object ApprovalV2Policy {
    fun keyAlias(risk: String): String = ApprovalsV2.keyAlias(risk)
    fun allowedScopes(approval: ApprovalsV2.Approval): List<String> = approval.scopes.filter { it == "once" || it == "session" }
}

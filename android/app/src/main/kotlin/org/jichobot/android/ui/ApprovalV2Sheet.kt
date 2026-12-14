package org.jichobot.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.jichobot.android.R
import org.jichobot.android.core.TypeScale
import org.jichobot.android.link.ApprovalsV2
import androidx.compose.ui.res.stringResource

@Composable
fun ApprovalV2Sheet(approval: ApprovalsV2.Approval, onDecide: (decision: String, scope: String) -> Unit) {
    val white = Color(tokens().heroText)
    val dim = Color(tokens().heroTextDim)
    BottomSheetHost(onDismiss = { }) {
        Chip(stringResource(R.string.approval_v2_risk, approval.risk))
        Text(approval.command, Modifier.padding(top = 12.dp), style = TypeScale.MONO.style(white).copy(fontFamily = FontFamily.Monospace), maxLines = 5, overflow = TextOverflow.Ellipsis)
        Text(stringResource(R.string.approval_v2_digest, approval.inputDigest.take(12)), Modifier.padding(top = 10.dp), style = TypeScale.LABEL.style(dim))
        Text(stringResource(R.string.approval_v2_source, approval.host), Modifier.padding(top = 4.dp), style = TypeScale.SECONDARY.style(dim), maxLines = 2, overflow = TextOverflow.Ellipsis)
        Row(Modifier.fillMaxWidth().padding(top = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PillButton(stringResource(R.string.action_deny), { onDecide("deny", "once") }, Modifier.weight(1f), PillKind.DANGER, onDark = true)
        }
        Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if ("once" in approval.scopes) PillButton(stringResource(R.string.approval_v2_allow_once), { onDecide("allow", "once") }, Modifier.weight(1f), PillKind.PRIMARY, onDark = true)
            if ("session" in approval.scopes) PillButton(stringResource(R.string.approval_v2_allow_session), { onDecide("allow", "session") }, Modifier.weight(1f), PillKind.PRIMARY, onDark = true)
        }
    }
}

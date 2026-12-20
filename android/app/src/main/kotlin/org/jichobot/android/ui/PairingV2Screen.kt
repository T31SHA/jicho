package org.jichobot.android.ui

import androidx.compose.foundation.layout.*
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.jichobot.android.app.AppModel
import org.jichobot.android.R
import org.jichobot.android.core.TypeScale
import org.jichobot.android.link.PairingV2Enrollment

@Composable
fun PairingV2Screen(model: AppModel) {
    val snapshot = model.pairingV2 ?: return
    Column(Modifier.fillMaxSize().padding(24.dp), verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
        Text(model.desktopName ?: androidx.compose.ui.res.stringResource(R.string.pair_v2_computer), style = TypeScale.TITLE.style(tokens().text.c()), textAlign = TextAlign.Center)
        Spacer(Modifier.height(20.dp))
        when (snapshot.state) {
            PairingV2Enrollment.State.WAITING -> Text(androidx.compose.ui.res.stringResource(R.string.pair_v2_waiting))
            PairingV2Enrollment.State.SAS -> {
                Text(snapshot.sas ?: "", fontSize = 48.sp, fontWeight = FontWeight.Bold)
                Text(androidx.compose.ui.res.stringResource(R.string.pair_v2_check), textAlign = TextAlign.Center, modifier = Modifier.padding(vertical = 16.dp))
                Button(onClick = { model.pairingCodesMatch() }) { Text(androidx.compose.ui.res.stringResource(R.string.pair_v2_match)) }
                OutlinedButton(onClick = { model.pairingCancel() }) { Text(androidx.compose.ui.res.stringResource(R.string.pair_v2_mismatch)) }
            }
            PairingV2Enrollment.State.DONE -> Text(androidx.compose.ui.res.stringResource(R.string.pair_v2_complete))
            PairingV2Enrollment.State.FAILED -> Text(androidx.compose.ui.res.stringResource(R.string.pair_v2_failed))
        }
    }
}

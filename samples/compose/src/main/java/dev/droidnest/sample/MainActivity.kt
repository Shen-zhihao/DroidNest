package dev.droidnest.sample

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.unit.dp

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val content = ComposeView(this)
        content.setContent {
            val completed = remember { mutableStateOf(false) }
            Column(
                modifier = Modifier.padding(20.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text("Compose sample")
                Spacer(Modifier.height(4.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    val done = completed.value
                    val status = remember(done) {
                        if (done) "Done" else (application as SampleApplication).status
                    }
                    val details = if (done) remember { mutableStateOf(false) } else null
                    Text(if (details != null && details.value) "Completed" else status)
                    Button(onClick = { completed.value = !completed.value }) {
                        Text(if (done) "Reset" else "Continue")
                    }
                    if (details != null) {
                        Button(onClick = { details.value = !details.value }) {
                            Text(if (details.value) "Hide" else "Details")
                        }
                    }
                }
            }
        }
        setContentView(content)
    }
}

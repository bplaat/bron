package com.example.hello

import android.os.Bundle
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import java.io.BufferedReader
import java.io.IOException
import java.io.InputStreamReader
import com.example.popup.Popup

class MainActivity : ComponentActivity() {
    private val LOG_TAG = "hello"

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)
        Log.i(LOG_TAG, "Hello from Kotlin!")

        // Keep the content out of the system bars
        val root = findViewById<View>(R.id.root)
        val padding = root.paddingLeft
        ViewCompat.setOnApplyWindowInsetsListener(root) { view, windowInsets ->
            val insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars())
            view.setPadding(
                padding + insets.left,
                padding + insets.top,
                padding + insets.right,
                padding + insets.bottom,
            )
            WindowInsetsCompat.CONSUMED
        }

        // Read the name from assets/name.txt and display it in the label
        try {
            BufferedReader(InputStreamReader(assets.open("name.txt"))).use { reader ->
                findViewById<TextView>(R.id.label).text = "Hello ${reader.readLine()} from Kotlin!"
            }
        } catch (e: IOException) {
            e.printStackTrace()
        }

        // Init button
        findViewById<Button>(R.id.button).setOnClickListener { Log.i(LOG_TAG, "Button clicked!") }

        // Init list
        findViewById<RecyclerView>(R.id.list).apply {
            layoutManager = LinearLayoutManager(this@MainActivity)
            adapter = NumbersAdapter()
        }

        // Show popup
        Popup(this, "Hello Android library!").show()
    }

    private class NumbersAdapter : RecyclerView.Adapter<NumbersAdapter.ViewHolder>() {
        class ViewHolder(val text: TextView) : RecyclerView.ViewHolder(text)

        override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): ViewHolder {
            val text = TextView(parent.context)
            text.setPadding(0, 16, 0, 16)
            return ViewHolder(text)
        }

        override fun onBindViewHolder(holder: ViewHolder, position: Int) {
            holder.text.text = "Item ${position + 1}"
        }

        override fun getItemCount() = 100
    }
}

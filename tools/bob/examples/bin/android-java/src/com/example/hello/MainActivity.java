package com.example.hello;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;

import android.os.Bundle;
import android.util.Log;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.activity.ComponentActivity;
import androidx.activity.EdgeToEdge;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.recyclerview.widget.LinearLayoutManager;
import androidx.recyclerview.widget.RecyclerView;

import com.example.popup.Popup;

import org.jspecify.annotations.Nullable;

public class MainActivity extends ComponentActivity {
    public static final String LOG_TAG = "hello";

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        EdgeToEdge.enable(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);
        Log.i(LOG_TAG, "Hello from Java!");

        // Keep the content out of the system bars
        var root = findViewById(R.id.root);
        var padding = root.getPaddingLeft();
        ViewCompat.setOnApplyWindowInsetsListener(root, (view, windowInsets) -> {
            var insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars());
            view.setPadding(
                padding + insets.left, padding + insets.top, padding + insets.right, padding + insets.bottom);
            return WindowInsetsCompat.CONSUMED;
        });

        // Read the name from assets/name.txt and display it in the label
        try (var reader =
                 new BufferedReader(new InputStreamReader(getAssets().open("name.txt"), StandardCharsets.UTF_8))) {
            ((TextView)findViewById(R.id.label)).setText("Hello " + reader.readLine() + " from Java!");
        } catch (IOException e) {
            Log.e(LOG_TAG, "Error reading greeting message", e);
        }

        // Init button
        findViewById(R.id.button).setOnClickListener(v -> { Log.i(LOG_TAG, "Button clicked!"); });

        // Init list
        RecyclerView list = findViewById(R.id.list);
        list.setLayoutManager(new LinearLayoutManager(this));
        list.setAdapter(new NumbersAdapter());

        // Show popup
        new Popup(this, "Hello Android library!").show();
    }

    private static class NumbersAdapter extends RecyclerView.Adapter<NumbersAdapter.ViewHolder> {
        private static class ViewHolder extends RecyclerView.ViewHolder {
            private final TextView text;

            ViewHolder(TextView text) {
                super(text);
                this.text = text;
            }
        }

        @Override
        public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
            var text = new TextView(parent.getContext());
            text.setPadding(0, 16, 0, 16);
            return new ViewHolder(text);
        }

        @Override
        public void onBindViewHolder(ViewHolder holder, int position) {
            holder.text.setText("Item " + (position + 1));
        }

        @Override
        public int getItemCount() {
            return 100;
        }
    }
}

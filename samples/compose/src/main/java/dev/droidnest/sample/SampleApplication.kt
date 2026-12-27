package dev.droidnest.sample

import android.app.Application

class SampleApplication : Application() {
    var status = ""
        private set

    override fun onCreate() {
        super.onCreate()
        val preferences = getSharedPreferences("sample", MODE_PRIVATE)
        preferences.edit().putString("status", "Ready").apply()
        status = preferences.getString("status", null) ?: "Unavailable"
    }
}

# The default rules for Android apps, like proguard-android-optimize.txt of Google

# Members that Android finds by their annotation or name
-keepattributes AnnotationDefault,EnclosingMethod,InnerClasses,RuntimeVisible*Annotations,Signature
-keepclassmembers class * {
    @android.webkit.JavascriptInterface <methods>;
}
-keepclassmembers class * implements android.os.Parcelable {
    public static final ** CREATOR;
}
-keepclassmembers public class * extends android.view.View {
    void set*(***);
    *** get*();
}
-keepclassmembers class * extends android.app.Activity {
    public void *(android.view.View);
}
-keepclassmembers enum * {
    public static **[] values();
    public static ** valueOf(java.lang.String);
}

# Methods that native code implements
-keepclasseswithmembernames,includedescriptorclasses class * {
    native <methods>;
}

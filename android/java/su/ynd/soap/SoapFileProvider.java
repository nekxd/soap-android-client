package su.ynd.soap;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;

import java.io.File;
import java.io.FileNotFoundException;

/**
 * Минимальный ContentProvider для установки скачанных APK на Android 7+:
 * начиная с API 24 передавать установщику file:// URI запрещено
 * (FileUriExposedException), поэтому отдаём файл из filesDir/downloads
 * через content://su.ynd.soap.files/<имя> с временным разрешением на чтение.
 */
public class SoapFileProvider extends ContentProvider {
    public static final String AUTHORITY = "su.ynd.soap.files";

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] selectionArgs, String sortOrder) {
        return null;
    }

    @Override
    public String getType(Uri uri) {
        return "application/vnd.android.package-archive";
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        return null;
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        return 0;
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        return 0;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        String name = uri.getLastPathSegment();
        if (name == null || name.length() == 0 || name.indexOf('/') >= 0 || name.indexOf('\\') >= 0
                || name.contains("..")) {
            throw new FileNotFoundException("bad name");
        }
        // Ищем файл во всех папках загрузок (общая Download/Soap, внешняя
        // Android/data/.../Download/Soap, приватная files/downloads).
        File file = null;
        for (File dir : SoapDownloads.candidateDirs(getContext())) {
            File f = new File(dir, name);
            if (f.exists() && f.isFile()) {
                file = f;
                break;
            }
        }
        if (file == null) {
            throw new FileNotFoundException(name);
        }
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
    }
}

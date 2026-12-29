package su.ynd.soap;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.DialogInterface;
import android.graphics.Typeface;
import android.os.Build;
import android.text.InputType;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.CompoundButton;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.RadioButton;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONObject;

/**
 * Настройки приложения (в стиле Holo Dark, без PreferenceActivity):
 *   • инстанция soap — свой адрес сервера (или стандартный soap.ynd.su);
 *   • аккаунт soap — вход/выход (сессия хранится в ядре и работает во всём WebView);
 *   • тихая установка APK через root (su + pm install).
 */
class SoapSettings {
    private final MainActivity act;

    private EditText instanceInput;
    private TextView accountStatus;
    private Button loginButton;
    private Button logoutButton;
    private CheckBox silentCheck;
    private AlertDialog dialog;

    SoapSettings(MainActivity activity) {
        this.act = activity;
    }

    void show() {
        JSONObject s = act.getSettingsJson();
        if (s == null) {
            s = new JSONObject();
        }

        ScrollView scroll = new ScrollView(act);
        LinearLayout root = new LinearLayout(act);
        root.setOrientation(LinearLayout.VERTICAL);
        int pad = act.dp(18);
        root.setPadding(pad, act.dp(14), pad, act.dp(10));
        scroll.addView(root, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        // --- Инстанция ---
        root.addView(sectionTitle("ИНСТАНЦИЯ SOAP"));
        root.addView(hint("Адрес сервера, с которым работает приложение. По умолчанию — https://soap.ynd.su. Можно указать собственную инстанцию (https:// или http://)."));
        instanceInput = new EditText(act);
        instanceInput.setSingleLine(true);
        instanceInput.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
        instanceInput.setTextSize(14f);
        instanceInput.setTypeface(act.typefaceRegular());
        instanceInput.setTextColor(0xffffffff);
        instanceInput.setHint("https://soap.ynd.su");
        instanceInput.setHintTextColor(0xff748595);
        instanceInput.setText(s.optString("instance", "https://soap.ynd.su"));
        instanceInput.setBackgroundResource(R.drawable.bg_input);
        instanceInput.setPadding(act.dp(10), act.dp(9), act.dp(10), act.dp(9));
        LinearLayout.LayoutParams inLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        inLp.topMargin = act.dp(8);
        root.addView(instanceInput, inLp);

        Button saveInstance = makeButton("Сохранить инстанцию", true);
        LinearLayout.LayoutParams btnLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        btnLp.topMargin = act.dp(10);
        root.addView(saveInstance, btnLp);
        saveInstance.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                saveInstance();
            }
        });

        // --- Аккаунт ---
        root.addView(divider());
        root.addView(sectionTitle("АККАУНТ SOAP"));
        accountStatus = new TextView(act);
        accountStatus.setTextSize(13.5f);
        accountStatus.setTypeface(act.typefaceRegular());
        accountStatus.setTextColor(0xffb9c6d2);
        LinearLayout.LayoutParams stLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        stLp.topMargin = act.dp(6);
        root.addView(accountStatus, stLp);

        LinearLayout accBtns = new LinearLayout(act);
        accBtns.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams accLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        accLp.topMargin = act.dp(10);
        root.addView(accBtns, accLp);
        loginButton = makeButton("Войти", true);
        logoutButton = makeButton("Выйти", false);
        LinearLayout.LayoutParams l1 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        l1.rightMargin = act.dp(8);
        accBtns.addView(loginButton, l1);
        accBtns.addView(logoutButton, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        loginButton.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                showLoginDialog(false);
            }
        });
        logoutButton.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                doLogout();
            }
        });

        // --- Тихая установка ---
        root.addView(divider());
        root.addView(sectionTitle("УСТАНОВКА ПРОГРАММ"));
        silentCheck = new CheckBox(act);
        silentCheck.setText("Тихая установка через root (su)");
        silentCheck.setTextSize(14f);
        silentCheck.setTypeface(act.typefaceMedium());
        silentCheck.setTextColor(0xffe8eef4);
        silentCheck.setChecked(s.optBoolean("silentInstall", false));
        LinearLayout.LayoutParams chkLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        chkLp.topMargin = act.dp(8);
        root.addView(silentCheck, chkLp);
        root.addView(hint("Скачанные из «Софта» APK устанавливаются командой su -c pm install -r -d без подтверждений. Требуется root (su). Если su недоступен или установка не удалась, приложение предложит обычный установщик."));
        silentCheck.setOnCheckedChangeListener(new CompoundButton.OnCheckedChangeListener() {
            public void onCheckedChanged(CompoundButton buttonView, boolean isChecked) {
                try {
                    JSONObject r = new JSONObject(MainActivity.nativeSetSilentInstall(isChecked));
                    if (r.optBoolean("toast", false) == false) {
                        // JSON-поле toast присутствует всегда — показываем текст.
                    }
                    if (r.has("toast")) {
                        act.toastMsg(r.optString("toast"));
                    }
                } catch (Throwable t) {
                    act.toastMsg("Не удалось сохранить настройку: " + t);
                }
            }
        });

        refreshAccount(s);

        AlertDialog.Builder builder = new AlertDialog.Builder(act);
        builder.setView(scroll);
        builder.setPositiveButton("Готово", null);
        dialog = builder.create();
        dialog.setOnDismissListener(new DialogInterface.OnDismissListener() {
            public void onDismiss(DialogInterface d) {
                dialog = null;
                act.settingsClosed();
            }
        });
        dialog.show();
    }

    void dismiss() {
        if (dialog != null) {
            try {
                if (dialog.isShowing()) {
                    dialog.dismiss();
                }
            } catch (Throwable ignored) {
            }
            dialog = null;
        }
    }

    void onDestroy() {
        dismiss();
    }

    // ------------------------------------------------------------------

    private void saveInstance() {
        final String typed = instanceInput.getText().toString().trim();
        if (typed.length() == 0) {
            instanceInput.setError("Укажите адрес инстанции");
            return;
        }
        JSONObject r;
        try {
            r = new JSONObject(MainActivity.nativeSetInstance(typed));
        } catch (Throwable t) {
            act.toastMsg("Ошибка сохранения: " + t);
            return;
        }
        if (!r.optBoolean("ok", false)) {
            String err = r.optString("error", "Некорректный адрес инстанции");
            new AlertDialog.Builder(act)
                    .setTitle("Неверный адрес инстанции")
                    .setMessage(err)
                    .setPositiveButton("Понятно", null)
                    .show();
            return;
        }
        instanceInput.setText(r.optString("instance", typed));
        boolean changed = r.optBoolean("changed", false);
        if (r.has("toast")) {
            act.toastMsg(r.optString("toast"));
        }
        if (changed) {
            refreshAccount(r);
            act.onInstanceChanged();
        } else {
            refreshAccount(r);
        }
    }

    private void refreshAccount(JSONObject s) {
        boolean loggedIn = s.optBoolean("loggedIn", false);
        if (loggedIn) {
            String nick = s.optString("nick", "");
            String login = s.optString("login", "");
            String text = "Вы вошли как " + (nick.length() > 0 ? nick : login);
            if (login.length() > 0 && !login.equals(nick)) {
                text += "\nЛогин: " + login;
            }
            text += "\nСессия действует в чате и на сайте.";
            accountStatus.setText(text);
            accountStatus.setTextColor(0xff99cc00);
            loginButton.setText("Сменить аккаунт");
            logoutButton.setVisibility(View.VISIBLE);
        } else {
            accountStatus.setText("Вы не вошли в аккаунт. Войдите, чтобы чат и сайт узнавали ваш ник и аккаунт.");
            accountStatus.setTextColor(0xffb9c6d2);
            loginButton.setText("Войти");
            logoutButton.setVisibility(View.GONE);
        }
    }

    private void showLoginDialog(boolean register) {
        LinearLayout box = new LinearLayout(act);
        box.setOrientation(LinearLayout.VERTICAL);
        int pad = act.dp(18);
        box.setPadding(pad, act.dp(10), pad, 0);

        final EditText login = new EditText(act);
        login.setHint("Логин или e-mail");
        login.setSingleLine(true);
        login.setInputType(InputType.TYPE_CLASS_TEXT);
        styleInput(login);
        box.addView(login);

        final EditText password = new EditText(act);
        password.setHint("Пароль");
        password.setSingleLine(true);
        password.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        styleInput(password);
        box.addView(password);

        if (!register) {
            box.addView(hint("Используются логин и пароль аккаунта soap. Пароль передаётся напрямую на выбранную инстанцию по HTTPS и не сохраняется на устройстве — хранится только cookie сессии."));
        }

        AlertDialog.Builder b = new AlertDialog.Builder(act);
        b.setTitle("Вход в аккаунт soap");
        b.setView(box);
        b.setPositiveButton("Войти", null);
        b.setNeutralButton("Регистрация", null);
        b.setNegativeButton("Отмена", null);
        final AlertDialog[] holder = new AlertDialog[1];
        holder[0] = b.create();
        holder[0].setOnShowListener(new DialogInterface.OnShowListener() {
            public void onShow(DialogInterface d) {
                holder[0].getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(new View.OnClickListener() {
                    public void onClick(View v) {
                        String l = login.getText().toString().trim();
                        String p = password.getText().toString();
                        if (l.length() == 0 || p.length() == 0) {
                            login.setError("Введите логин и пароль");
                            return;
                        }
                        doLogin(holder[0], l, p);
                    }
                });
                holder[0].getButton(AlertDialog.BUTTON_NEUTRAL).setOnClickListener(new View.OnClickListener() {
                    public void onClick(View v) {
                        holder[0].dismiss();
                        // Регистрация — на штатной странице сайта с темой Soap.
                        act.loadLocalUrl("/login.html?tab=reg&back=chat.html");
                    }
                });
            }
        });
        holder[0].show();
    }

    private void styleInput(EditText input) {
        input.setTextSize(14f);
        input.setTypeface(act.typefaceRegular());
        input.setTextColor(0xffffffff);
        input.setHintTextColor(0xff748595);
        input.setBackgroundResource(R.drawable.bg_input);
        input.setPadding(act.dp(10), act.dp(9), act.dp(10), act.dp(9));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.topMargin = act.dp(8);
        input.setLayoutParams(lp);
    }

    private void doLogin(final AlertDialog loginDialog, final String login, final String password) {
        final String instance = act.getSettingsJson() != null
                ? act.getSettingsJson().optString("instance", "https://soap.ynd.su") : "https://soap.ynd.su";
        act.toastMsg("Вход…");
        new Thread(new Runnable() {
            public void run() {
                JSONObject r;
                try {
                    r = new JSONObject(MainActivity.nativeLogin(login, password));
                } catch (Throwable t) {
                    r = new JSONObject();
                    try {
                        r.put("ok", false);
                        r.put("error", "Ошибка входа: " + t);
                    } catch (Throwable ignored) {
                    }
                }
                final JSONObject result = r;
                act.runOnUiThread(new Runnable() {
                    public void run() {
                        if (result.optBoolean("ok", false)) {
                            try {
                                if (loginDialog != null && loginDialog.isShowing()) {
                                    loginDialog.dismiss();
                                }
                            } catch (Throwable ignored) {
                            }
                            if (result.has("toast")) {
                                act.toastMsg(result.optString("toast"));
                            }
                            refreshAccount(result);
                            act.onAccountChanged();
                        } else {
                            String err = result.optString("error", "Не удалось войти");
                            new AlertDialog.Builder(act)
                                    .setTitle("Вход не выполнен")
                                    .setMessage(err + "\n\nИнстанция: " + instance)
                                    .setPositiveButton("Понятно", null)
                                    .show();
                        }
                    }
                });
            }
        }, "soap-login").start();
    }

    private void doLogout() {
        new Thread(new Runnable() {
            public void run() {
                JSONObject r;
                try {
                    r = new JSONObject(MainActivity.nativeLogout());
                } catch (Throwable t) {
                    r = new JSONObject();
                }
                final JSONObject result = r;
                act.runOnUiThread(new Runnable() {
                    public void run() {
                        if (result.has("toast")) {
                            act.toastMsg(result.optString("toast"));
                        }
                        refreshAccount(result);
                        act.onAccountChanged();
                    }
                });
            }
        }, "soap-logout").start();
    }

    // ------------------------------------------------------------------

    private TextView sectionTitle(String text) {
        TextView tv = new TextView(act);
        tv.setText(text);
        tv.setTextSize(12f);
        tv.setTypeface(act.typefaceBold());
        tv.setTextColor(0xffff9a2e);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.topMargin = act.dp(4);
        lp.bottomMargin = act.dp(2);
        tv.setLayoutParams(lp);
        return tv;
    }

    private TextView hint(String text) {
        TextView tv = new TextView(act);
        tv.setText(text);
        tv.setTextSize(12f);
        tv.setLineSpacing(act.dp(2), 1f);
        tv.setTypeface(act.typefaceRegular());
        tv.setTextColor(0xff8fa3b4);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.topMargin = act.dp(6);
        tv.setLayoutParams(lp);
        return tv;
    }

    private View divider() {
        View v = new View(act);
        v.setBackgroundColor(0xff263747);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, act.dp(1));
        lp.topMargin = act.dp(16);
        lp.bottomMargin = act.dp(6);
        v.setLayoutParams(lp);
        return v;
    }

    private Button makeButton(String text, boolean primary) {
        Button b = new Button(act);
        b.setText(text);
        b.setTextSize(13f);
        b.setTypeface(act.typefaceMedium());
        b.setTextColor(primary ? 0xff04161f : 0xff66d3f0);
        b.setBackgroundResource(primary ? R.drawable.bg_button_primary : R.drawable.bg_button_ghost);
        b.setPadding(act.dp(14), act.dp(8), act.dp(14), act.dp(8));
        return b;
    }
}

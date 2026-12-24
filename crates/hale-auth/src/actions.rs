//! What a program wants to do, in the words of the person in front of the screen. polkit's own
//! sentences speak of rights ("authentication is required to…"); these say what will be different.

use crate::order::Order;
use hale_told::clean;
use hale_ui::{Words, same, t};

/// An action in plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    /// What will happen: `Bir uygulama kurulacak`.
    pub what: Words,
    /// What follows from it, if that is not obvious.
    pub note: Option<Words>,
    /// The things it is about: a service, a disk, a command.
    pub facts: Vec<Fact>,
}

/// One thing with its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    /// What it is: `Hizmet`.
    pub name: Words,
    /// Which one.
    pub value: String,
    /// It is something one could type.
    pub code: bool,
}

/// Name of the action (a `*` at its end stands for anything), Turkish, English.
type Line = (&'static str, &'static str, &'static str);

const FLATPAK: &str = "org.freedesktop.Flatpak.";
const SYSTEM: &str = "org.projectatomic.rpmostree1.";
const NETWORK: &str = "org.freedesktop.NetworkManager.";
const LOGIN: &str = "org.freedesktop.login1.";
const DISKS: &str = "org.freedesktop.udisks2.";
const FIRMWARE: &str = "org.freedesktop.fwupd.";

/// Actions that belong to one service, by its prefix. The first that fits counts.
const GROUPS: &[(&str, &[Line])] = &[
    (
        FLATPAK,
        &[
            ("app-install", "Bir uygulama kurulacak", "An app will be installed"),
            ("app-update", "Bir uygulama güncellenecek", "An app will be updated"),
            ("app-uninstall", "Bir uygulama kaldırılacak", "An app will be removed"),
            ("install-bundle", "Bir dosyadan uygulama kurulacak", "An app will be installed from a file"),
            ("runtime-install", "Uygulamaların ortak parçaları kurulacak", "Shared parts of apps will be installed"),
            ("runtime-update", "Uygulamaların ortak parçaları güncellenecek", "Shared parts of apps will be updated"),
            ("runtime-uninstall", "Uygulamaların ortak parçaları kaldırılacak", "Shared parts of apps will be removed"),
            (
                "override-parental*",
                "Ebeveyn denetiminin engellediği bir uygulama kurulacak",
                "An app that parental controls block will be installed",
            ),
            ("configure", "Uygulama kurulumunun ayarları değişecek", "The settings for installing apps will change"),
            ("configure-remote", "Uygulama kaynakları değişecek", "The sources for apps will change"),
            ("modify-repo", "Uygulama deposu değişecek", "The store of installed apps will change"),
            ("*", "Uygulama kaynakları yenilenecek", "The sources for apps will be refreshed"),
        ],
    ),
    (
        SYSTEM,
        &[
            ("install-*", "Sistem paketleri değişecek", "System packages will change"),
            ("override", "Sistemin bir parçası değiştirilecek", "A part of the system will be replaced"),
            ("upgrade", "Sistem güncellenecek", "The system will be updated"),
            ("deploy", "Sistem belirli bir sürüme geçecek", "The system will move to a certain version"),
            ("rebase", "Sistem başka bir kaynağa geçecek", "The system will move to another source"),
            ("rollback", "Sistem önceki sürüme dönecek", "The system will go back to the version before"),
            ("bootconfig", "Açılış ayarları değişecek", "The start settings will change"),
            ("cancel", "Süren sistem işi durdurulacak", "The running system task will be stopped"),
            ("cleanup", "Sistemin bekleyen değişiklikleri silinecek", "Pending changes to the system will be deleted"),
            ("repo-modify", "Sistem kaynakları değişecek", "The sources of the system will change"),
            ("finalize-deployment", "Hazır güncelleme uygulanacak", "The prepared update will be applied"),
            ("*", "Sistem güncellemeleri denetlenecek", "System updates will be checked"),
        ],
    ),
    (
        "org.freedesktop.systemd1.",
        &[
            ("manage-units", "Bir sistem hizmeti değişecek", "A system service will change"),
            (
                "manage-unit-files",
                "Bilgisayarla başlayan hizmetler değişecek",
                "What starts with the computer will change",
            ),
            ("reload-daemon", "Hizmetlerin ayarları yeniden okunacak", "The settings of services will be read again"),
            ("set-environment", "Hizmetlerin çalışma ortamı değişecek", "The environment of services will change"),
            ("reply-password", "Bir hizmetin sorduğu parola verilecek", "A password will be given to a service"),
            ("*", "Sistem hizmetleri değişecek", "System services will change"),
        ],
    ),
    (
        NETWORK,
        &[
            ("settings.modify.system", "Bir ağ bağlantısı değişecek", "A network connection will change"),
            ("settings.modify.own", "Bir ağ bağlantısı değişecek", "A network connection will change"),
            (
                "settings.modify.hostname",
                "Bilgisayarın ağdaki adı değişecek",
                "The name of the computer on the network will change",
            ),
            ("settings.modify.global-dns", "DNS ayarı değişecek", "The DNS settings will change"),
            ("enable-disable-network", "Ağ açılacak ya da kapatılacak", "Networking will be turned on or off"),
            ("enable-disable-wifi", "Wi-Fi açılacak ya da kapatılacak", "Wi-Fi will be turned on or off"),
            ("enable-disable-wwan", "Mobil ağ açılacak ya da kapatılacak", "Mobile data will be turned on or off"),
            ("wifi.share.*", "Bu bilgisayar bir Wi-Fi ağı yayınlayacak", "This computer will offer a Wi-Fi network"),
            ("wifi.scan", "Çevredeki Wi-Fi ağları aranacak", "Wi-Fi networks nearby will be searched"),
            (
                "network-control",
                "Bir ağ bağlantısı açılacak ya da kapatılacak",
                "A network connection will be turned on or off",
            ),
            (
                "checkpoint-rollback",
                "Ağ ayarları saklanacak ya da geri alınacak",
                "Network settings will be saved or restored",
            ),
            ("*", "Ağ ayarları değişecek", "Network settings will change"),
        ],
    ),
    (
        "org.freedesktop.ModemManager1.",
        &[("*", "Mobil ağ aygıtı ayarlanacak", "The mobile data device will be set up")],
    ),
    (
        "org.freedesktop.resolve1.",
        &[
            ("dump-*", "DNS kayıtları okunacak", "DNS records will be read"),
            ("subscribe-*", "DNS sorguları izlenecek", "DNS requests will be watched"),
            ("*", "DNS ayarı değişecek", "The DNS settings will change"),
        ],
    ),
    (
        "org.freedesktop.timedate1.",
        &[
            ("set-time", "Tarih ve saat değişecek", "Date and time will change"),
            ("set-timezone", "Saat dilimi değişecek", "The time zone will change"),
            ("set-local-rtc", "Donanım saatinin ayarı değişecek", "The setting of the hardware clock will change"),
            ("*", "Saatin internetten alınması değişecek", "Setting the time from the internet will change"),
        ],
    ),
    (
        "org.freedesktop.timesync1.",
        &[("*", "Saatin alındığı sunucular değişecek", "The servers that give the time will change")],
    ),
    (
        "org.freedesktop.locale1.",
        &[
            ("set-locale", "Sistemin dili değişecek", "The language of the system will change"),
            ("*", "Sistemin klavye düzeni değişecek", "The keyboard layout of the system will change"),
        ],
    ),
    (
        "org.freedesktop.hostname1.",
        &[
            (
                "set-machine-info",
                "Bilgisayarın tanıtım bilgileri değişecek",
                "The description of the computer will change",
            ),
            ("set-*", "Bilgisayarın adı değişecek", "The name of the computer will change"),
            ("*", "Bilgisayarın seri numarası okunacak", "The serial number of the computer will be read"),
        ],
    ),
    (
        LOGIN,
        &[
            ("power-off*", "Bilgisayar kapatılacak", "The computer will be shut down"),
            ("halt*", "Bilgisayar kapatılacak", "The computer will be shut down"),
            ("reboot*", "Bilgisayar yeniden başlatılacak", "The computer will be restarted"),
            ("suspend*", "Bilgisayar uyuyacak", "The computer will go to sleep"),
            ("hibernate*", "Bilgisayar derin uykuya geçecek", "The computer will hibernate"),
            ("set-reboot-*", "Sonraki açılışın ayarı değişecek", "The setting for the next start will change"),
            (
                "inhibit-*",
                "Bilgisayarın kapanması ya da uyuması engellenecek",
                "The computer will be kept from shutting down or sleeping",
            ),
            ("lock-sessions", "Bütün oturumlar kilitlenecek", "All sessions will be locked"),
            (
                "set-*linger",
                "Arka plandaki programlar oturum kapanınca da çalışacak",
                "Programs in the background will go on after logging out",
            ),
            ("attach-device", "Bir aygıt başka bir çalışma yerine verilecek", "A device will be given to another seat"),
            ("set-wall-message", "Herkese bir ileti gösterilecek", "Everybody will be shown a message"),
            ("*", "Açık oturumlar yönetilecek", "Open sessions will be managed"),
        ],
    ),
    (
        "org.freedesktop.accounts.",
        &[
            ("change-own-password", "Parolan değişecek", "Your password will change"),
            ("change-own-user-data", "Hesabındaki bilgiler değişecek", "The details of your account will change"),
            ("set-login-option", "Oturum açma ayarları değişecek", "The settings for logging in will change"),
            ("*", "Kullanıcı hesapları değişecek", "User accounts will change"),
        ],
    ),
    (
        "org.freedesktop.home1.",
        &[
            ("create-home", "Yeni bir kullanıcı eklenecek", "A new user will be added"),
            ("remove-home", "Bir kullanıcı ve dosyaları silinecek", "A user and their files will be deleted"),
            ("passwd-home", "Bir kullanıcının parolası değişecek", "The password of a user will change"),
            ("*", "Kullanıcı hesapları değişecek", "User accounts will change"),
        ],
    ),
    (
        "net.reactivated.fprint.",
        &[
            (
                "device.setusername",
                "Başka birinin parmak izleri yönetilecek",
                "Fingerprints of another person will be managed",
            ),
            ("*", "Parmak izi eklenecek ya da silinecek", "A fingerprint will be added or deleted"),
        ],
    ),
    (
        DISKS,
        &[
            ("filesystem-mount*", "Bir disk kullanıma açılacak", "A disk will be opened for use"),
            ("filesystem-fstab", "Bir disk kullanıma açılacak ya da kapatılacak", "A disk will be opened or closed"),
            (
                "filesystem-unmount*",
                "Başka birinin açtığı disk kapatılacak",
                "A disk that someone else opened will be closed",
            ),
            (
                "filesystem-take-ownership",
                "Diskteki bütün dosyalar senin olacak",
                "All files on the disk will become yours",
            ),
            ("encrypted-unlock*", "Şifreli bir disk açılacak", "An encrypted disk will be unlocked"),
            ("encrypted-lock*", "Şifreli bir disk kilitlenecek", "An encrypted disk will be locked"),
            (
                "encrypted-change*",
                "Şifreli bir diskin parolası değişecek",
                "The password of an encrypted disk will change",
            ),
            ("loop-*", "Bir disk görüntüsü kullanılacak", "A disk image will be used"),
            ("manage-swapspace", "Takas alanı değişecek", "The swap space will change"),
            ("manage-md-raid", "Birleşik diskler (RAID) değişecek", "Combined disks (RAID) will change"),
            ("power-off-drive*", "Bir diskin gücü kesilecek", "A disk will be powered off"),
            ("eject-media*", "Bir disk çıkarılacak", "A disk will be ejected"),
            ("modify-device*", "Bir diskin içeriği değişecek", "The content of a disk will change"),
            ("open-device*", "Bir diske doğrudan erişilecek", "A disk will be accessed directly"),
            (
                "modify-system-configuration",
                "Disklerin açılıştaki ayarları değişecek",
                "How disks are opened at the start will change",
            ),
            (
                "read-system-configuration-secrets",
                "Kayıtlı disk parolaları okunacak",
                "Saved disk passwords will be read",
            ),
            ("ata-secure-erase", "Diskteki her şey silinecek", "Everything on the disk will be deleted"),
            ("nvme-sanitize", "Diskteki her şey silinecek", "Everything on the disk will be deleted"),
            ("nvme-format-namespace", "Diskteki her şey silinecek", "Everything on the disk will be deleted"),
            ("ata-smart-*", "Disk sağlık denetimi yapılacak", "The health of a disk will be checked"),
            ("nvme-smart-*", "Disk sağlık denetimi yapılacak", "The health of a disk will be checked"),
            ("ata-standby*", "Bir disk uykuya geçecek", "A disk will go to sleep"),
            ("nvme-*", "Ağdaki disklerin ayarı değişecek", "The settings for disks on the network will change"),
            ("cancel-job*", "Süren bir disk işi durdurulacak", "A running disk task will be stopped"),
            ("*", "Disk ayarları değişecek", "Disk settings will change"),
        ],
    ),
    ("org.kde.kpmcore.", &[("*", "Disk bölümleri değişecek", "Disk partitions will change")]),
    (
        FIRMWARE,
        &[
            (
                "update-internal*",
                "Bilgisayarın donanım yazılımı güncellenecek",
                "The firmware of the computer will be updated",
            ),
            (
                "downgrade-internal*",
                "Bilgisayarın donanım yazılımı eski sürüme dönecek",
                "The firmware of the computer will go back to an older version",
            ),
            (
                "update-hotplug*",
                "Bir aygıtın donanım yazılımı güncellenecek",
                "The firmware of a device will be updated",
            ),
            (
                "downgrade-hotplug*",
                "Bir aygıtın donanım yazılımı eski sürüme dönecek",
                "The firmware of a device will go back to an older version",
            ),
            ("device-activate", "Yeni donanım yazılımına geçilecek", "The new firmware will be put to use"),
            ("device-unlock", "Bir aygıtın kilidi açılacak", "A device will be unlocked"),
            ("get-bios-settings", "Donanım ayarları (BIOS) okunacak", "The hardware settings (BIOS) will be read"),
            ("set-bios-settings", "Donanım ayarları (BIOS) değişecek", "The hardware settings (BIOS) will change"),
            ("*-remote", "Donanım yazılımının kaynakları değişecek", "The sources for firmware will change"),
            (
                "*host-security-attr",
                "Donanımın bir güvenlik ayarı değişecek",
                "A security setting of the hardware will change",
            ),
            ("*", "Donanım yazılımının ayarları değişecek", "The settings for firmware will change"),
        ],
    ),
    (
        "org.freedesktop.bolt.",
        &[
            (
                "manage",
                "Thunderbolt aygıtlarının ayarları değişecek",
                "The settings for Thunderbolt devices will change",
            ),
            ("*", "Bir Thunderbolt aygıtına güvenilecek", "A Thunderbolt device will be trusted"),
        ],
    ),
    (
        "org.fedoraproject.FirewallD1.",
        &[
            ("*.info", "Güvenlik duvarının ayarları okunacak", "The settings of the firewall will be read"),
            ("*", "Güvenlik duvarı değişecek", "The firewall will change"),
        ],
    ),
    (
        "org.kde.",
        &[
            ("fontinst.manage", "Herkes için yazı tipleri değişecek", "Fonts will change for everyone"),
            ("kio.admin.commands", "Dosyalara yönetici olarak erişilecek", "Files will be accessed as administrator"),
            (
                "ktexteditor6.katetextbuffer.savefile",
                "Korunan bir dosya kaydedilecek",
                "A protected file will be saved",
            ),
            (
                "ksysguard.processlisthelper.sendsignal",
                "Sana ait olmayan bir program durdurulacak",
                "A program that is not yours will be stopped",
            ),
            (
                "ksysguard.processlisthelper.*",
                "Bir programın önceliği değişecek",
                "The priority of a program will change",
            ),
            (
                "powerdevil.chargethresholdhelper.*",
                "Pilin dolma sınırı değişecek",
                "The charge limit of the battery will change",
            ),
            (
                "kcontrol.kcmplasmalogin.*",
                "Oturum açma ekranının ayarları değişecek",
                "The settings of the login screen will change",
            ),
            ("kcontrol.*", "Bir sistem ayarı değişecek", "A system setting will change"),
        ],
    ),
    (
        "org.freedesktop.color-manager.",
        &[("*", "Herkes için bir renk profili kurulacak", "A color profile will be installed for everyone")],
    ),
    ("org.freedesktop.sysupdate1.", &[("*", "Sistem güncellenecek", "The system will be updated")]),
    (
        "io.systemd.",
        &[
            ("credentials.*", "Korunan bir sistem parolası okunacak", "A protected system password will be read"),
            ("cryptenroll.*", "Şifreli bir diskin anahtarları değişecek", "The keys of an encrypted disk will change"),
            ("mount-file-system.*", "Bir disk görüntüsü kullanılacak", "A disk image will be used"),
            ("sysinstall.*", "Bir sistem diske kurulacak", "A system will be installed on a disk"),
            ("storage.*", "Bir depolama alanına erişilecek", "A storage area will be accessed"),
            ("*ext.manage", "Sistemin eklentileri değişecek", "Extensions of the system will change"),
        ],
    ),
];

/// What follows from an action that is not obvious.
const NOTES: &[Line] = &[
    (
        "org.freedesktop.Flatpak.app-install",
        "Bu bilgisayarı kullanan herkes onu açabilir.",
        "Everyone who uses this computer can open it.",
    ),
    (
        "org.freedesktop.Flatpak.app-uninstall",
        "Bu bilgisayarı kullanan herkes için kaldırılır.",
        "It is removed for everyone who uses this computer.",
    ),
    (
        "org.projectatomic.rpmostree1.upgrade",
        "Yeni sürüm bir sonraki açılışta başlar.",
        "The new version starts the next time the computer is turned on.",
    ),
    (
        "org.projectatomic.rpmostree1.install-*",
        "Değişiklik bir sonraki açılışta görünür.",
        "The change shows the next time the computer is turned on.",
    ),
    (
        "org.projectatomic.rpmostree1.rollback",
        "Eski sürüm bir sonraki açılışta başlar.",
        "The old version starts the next time the computer is turned on.",
    ),
    (
        "org.freedesktop.NetworkManager.settings.modify.system",
        "Bu bilgisayarı kullanan herkes için geçerli olur.",
        "It applies to everyone who uses this computer.",
    ),
    (
        "org.freedesktop.login1.*-multiple-sessions",
        "Başka birinin oturumu hâlâ açık, kaydetmediği işler kaybolur.",
        "Someone else is still logged in and loses what they have not saved.",
    ),
    (
        "org.freedesktop.login1.*-ignore-inhibit",
        "Bir program şu anda buna engel oluyor.",
        "A program is keeping this from happening right now.",
    ),
    ("org.freedesktop.udisks2.modify-device*", "Diskteki dosyalar silinebilir.", "Files on the disk may be deleted."),
    (
        "org.freedesktop.udisks2.open-device*",
        "Program diskteki her şeyi okuyup değiştirebilir.",
        "The program can read and change everything on the disk.",
    ),
    ("org.freedesktop.udisks2.ata-secure-erase", "Bu geri alınamaz.", "This cannot be undone."),
    ("org.freedesktop.udisks2.nvme-sanitize", "Bu geri alınamaz.", "This cannot be undone."),
    ("org.freedesktop.udisks2.nvme-format-namespace", "Bu geri alınamaz.", "This cannot be undone."),
    ("org.freedesktop.home1.remove-home", "Bu geri alınamaz.", "This cannot be undone."),
    ("org.kde.kpmcore.*", "Disklerdeki dosyalar silinebilir.", "Files on the disks may be deleted."),
    (
        "org.freedesktop.fwupd.*-internal*",
        "Bitene kadar bilgisayarı kapatma.",
        "Do not turn the computer off until it is done.",
    ),
    ("org.freedesktop.fwupd.*-hotplug*", "Bitene kadar aygıtı çıkarma.", "Do not unplug the device until it is done."),
    (
        "org.kde.kio.admin.*",
        "Program her dosyayı okuyup değiştirebilir.",
        "The program can read and change every file.",
    ),
    (
        "org.freedesktop.policykit.exec",
        "Program sistemdeki her şeyi değiştirebilir.",
        "The program can change everything on the system.",
    ),
];

/// The verbs of systemd for one service.
const VERBS: &[Line] = &[
    ("start", "Bir sistem hizmeti başlatılacak", "A system service will be started"),
    ("stop", "Bir sistem hizmeti durdurulacak", "A system service will be stopped"),
    ("reload", "Bir sistem hizmeti ayarlarını yeniden okuyacak", "A system service will read its settings again"),
    ("*restart", "Bir sistem hizmeti yeniden başlatılacak", "A system service will be restarted"),
    ("kill", "Bir sistem hizmeti zorla durdurulacak", "A system service will be forced to stop"),
];

fn fits(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((start, end)) => {
            // At most one more star, at the end.
            let end = end.trim_end_matches('*');
            let rest = name.strip_prefix(start);
            rest.is_some_and(|r| if pattern.ends_with('*') { r.contains(end) } else { r.ends_with(end) })
        }
    }
}

fn find(lines: &[Line], name: &str) -> Option<Words> {
    lines.iter().find(|(pattern, ..)| fits(pattern, name)).map(|(_, tr, en)| t(*tr, *en))
}

/// Says what is going to happen.
pub fn tell(order: &Order) -> Told {
    let facts = facts(order);
    let detail = |name| order.detail(name).map(clean).filter(|v| !v.is_empty());
    let known = GROUPS.iter().find_map(|(prefix, lines)| find(lines, order.action.strip_prefix(prefix)?));
    let mut note = find(NOTES, &order.action);
    let what = match order.action.as_str() {
        "org.freedesktop.policykit.exec" => run_as(&detail("program"), detail("user").as_deref()),
        "org.freedesktop.systemd1.manage-units" => detail("verb").and_then(|v| find(VERBS, &v)).or(known),
        _ => known,
    };
    let what = what.unwrap_or_else(|| {
        // Nobody has told us about this one: polkit's own sentence has to do.
        let own = clean(&order.message);
        note = (!own.is_empty()).then(|| same(own));
        t("Sistemde bir şey değişecek", "Something on the system will change")
    });
    Told { what, note, facts }
}

/// `gparted yönetici olarak çalışacak`
fn run_as(program: &Option<String>, user: Option<&str>) -> Option<Words> {
    let name = program.as_deref()?.rsplit('/').next().filter(|n| !n.is_empty())?;
    Some(match user {
        None | Some("root") => {
            t(format!("{name} yönetici olarak çalışacak"), format!("{name} will run as administrator"))
        }
        Some(user) => t(format!("{name}, {user} olarak çalışacak"), format!("{name} will run as {user}")),
    })
}

fn facts(order: &Order) -> Vec<Fact> {
    let mut all = Vec::new();
    let mut add = |detail: &str, name: Words, code: bool| {
        if let Some(value) = order.detail(detail).map(clean).filter(|v| !v.is_empty()) {
            all.push(Fact { name, value, code });
        }
    };
    let action = order.action.as_str();
    if action == "org.freedesktop.policykit.exec" {
        add("command_line", t("Komut", "Command"), true);
    } else if action.starts_with("org.freedesktop.systemd1.") {
        add("unit", t("Hizmet", "Service"), false);
    } else if action.starts_with(FLATPAK) {
        add("ref", t("Uygulama", "App"), false);
        add("path", t("Dosya", "File"), true);
        add("origin", t("Kaynak", "Source"), false);
    } else if action.starts_with(DISKS) {
        add("drive", t("Disk", "Disk"), false);
        add("device", t("Aygıt", "Device"), true);
    }
    for fact in &mut all {
        fact.value = shorter(&fact.value);
    }
    all
}

/// `app/org.gimp.GIMP/x86_64/stable` is `org.gimp.GIMP`, `cups.service` is `cups`.
fn shorter(value: &str) -> String {
    let parts: Vec<&str> = value.split('/').collect();
    match parts.as_slice() {
        ["app" | "runtime", id, _, _] => (*id).to_owned(),
        _ => value.strip_suffix(".service").unwrap_or(value).to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hale_ui::Lang;

    fn order(action: &str, details: &[(&str, &str)]) -> Order {
        let details = details.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())).collect();
        Order { action: action.into(), message: "Authentication is required.".into(), details, ..Order::default() }
    }

    fn tr(told: &Told) -> &str {
        told.what.get(Lang::Tr)
    }

    #[test]
    fn actions_have_their_words() {
        let is = |action: &str, words: &str| assert_eq!(tr(&tell(&order(action, &[]))), words, "{action}");
        is("org.freedesktop.Flatpak.app-install", "Bir uygulama kurulacak");
        is(
            "org.freedesktop.Flatpak.override-parental-controls-update",
            "Ebeveyn denetiminin engellediği bir uygulama kurulacak",
        );
        is("org.freedesktop.login1.power-off-multiple-sessions", "Bilgisayar kapatılacak");
        is("org.freedesktop.fwupd.modify-remote", "Donanım yazılımının kaynakları değişecek");
        is("org.fedoraproject.FirewallD1.config.info", "Güvenlik duvarının ayarları okunacak");
        is("org.fedoraproject.FirewallD1.config", "Güvenlik duvarı değişecek");
        is("org.kde.ksysguard.processlisthelper.renice", "Bir programın önceliği değişecek");
        is("org.freedesktop.udisks2.modify-device-system", "Bir diskin içeriği değişecek");
    }

    #[test]
    fn a_service_is_named_with_what_happens_to_it() {
        let told =
            tell(&order("org.freedesktop.systemd1.manage-units", &[("unit", "cups.service"), ("verb", "restart")]));
        assert_eq!(tr(&told), "Bir sistem hizmeti yeniden başlatılacak");
        assert_eq!((told.facts[0].value.as_str(), told.facts.len()), ("cups", 1));
        let told = tell(&order("org.freedesktop.systemd1.manage-units", &[("verb", "try-restart")]));
        assert_eq!(tr(&told), "Bir sistem hizmeti yeniden başlatılacak");
        let told = tell(&order("org.freedesktop.systemd1.manage-units", &[("verb", "set-property")]));
        assert_eq!(tr(&told), "Bir sistem hizmeti değişecek");
    }

    #[test]
    fn a_program_that_runs_as_root_is_named() {
        let details = [("program", "/usr/bin/gparted"), ("user", "root"), ("command_line", "/usr/bin/gparted\n --x")];
        let told = tell(&order("org.freedesktop.policykit.exec", &details));
        assert_eq!(tr(&told), "gparted yönetici olarak çalışacak");
        assert_eq!(
            told.facts[0],
            Fact { name: t("Komut", "Command"), value: "/usr/bin/gparted --x".into(), code: true }
        );
        let told = tell(&order("org.freedesktop.policykit.exec", &[("program", "/bin/id"), ("user", "ayşe")]));
        assert_eq!(tr(&told), "id, ayşe olarak çalışacak");
    }

    #[test]
    fn an_unknown_action_speaks_for_itself() {
        let told = tell(&order("com.example.thing", &[]));
        assert_eq!(tr(&told), "Sistemde bir şey değişecek");
        assert_eq!(told.note, Some(same("Authentication is required.")));
        assert!(told.facts.is_empty());
    }

    #[test]
    fn the_rules_for_texts_hold() {
        let all = GROUPS.iter().flat_map(|g| g.1).chain(NOTES).chain(VERBS);
        for (name, tr, en) in all {
            for text in [tr, en] {
                assert!(!text.contains('!') && text.chars().count() <= 70, "{name}: {text}");
            }
            assert!(!tr.to_lowercase().contains("lütfen"), "{name}: {tr}");
        }
        for (prefix, lines) in GROUPS {
            assert!(prefix.ends_with('.') && !lines.is_empty());
        }
    }
}

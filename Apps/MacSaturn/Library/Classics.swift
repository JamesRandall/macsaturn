import Foundation

/// MacSaturn's Top 25: what to look out on your shelves. It's a guide, not
/// a shop: each lights up when your own disc of it is in the library.
struct Classic: Identifiable, Hashable {
    let rank: Int
    let title: String
    let year: Int
    let developer: String
    let genre: String
    let blurb: String
    /// What else it's been called: elsewhere, or by its own disc.
    var also: [String] = []
    let hue: Double
    var pad = "a controller"
    var id: Int { rank }

    private static func plain(_ s: String) -> String { s.lowercased().replacingOccurrences(of: "&", with: "and").filter { $0.isLetter || $0.isNumber } }
    private static let byName: [String: Classic] = Dictionary(all.flatMap { c in ([c.title] + c.also).map { (plain($0), c) } }, uniquingKeysWith: { a, _ in a })

    /// By a file's name, or by what the disc calls itself.
    static func matching(title: String, header: String?) -> Classic? {
        byName[plain(title)] ?? header.flatMap { byName[plain($0)] }
    }

    static let all: [Classic] = [
        .init(rank: 1, title: "NiGHTS into Dreams…", year: 1996, developer: "Sonic Team", genre: "Flying", blurb: "Two children’s dreams, and a jester who flies loops through them. It feels like nothing else, and the 3D pad was made for it.", also: ["NiGHTS into Dreams", "NIGHTS"], hue: 0.76, pad: "the 3D pad"),
        .init(rank: 2, title: "Panzer Dragoon Saga", year: 1998, developer: "Team Andromeda", genre: "Role-playing", blurb: "Four discs, a dragon that changes shape as you ride it, and battles that circle and never stop. Rare, and worth the fuss.", also: ["Azel - Panzer Dragoon RPG", "Azel: Panzer Dragoon RPG", "PANZER DRAGOON SAGA"], hue: 0.58),
        .init(rank: 3, title: "Radiant Silvergun", year: 1998, developer: "Treasure", genre: "Shooter", blurb: "Seven weapons from the start, bosses with names and motives, and points for chaining colours. A puzzle at a hundred miles an hour.", hue: 0.02, pad: "two controllers"),
        .init(rank: 4, title: "Panzer Dragoon II Zwei", year: 1996, developer: "Team Andromeda", genre: "Shooter", blurb: "A lonely boy, a dragon that isn’t supposed to fly, and some of the most beautiful places on the console.", also: ["Panzer Dragoon Zwei", "PANZER DRAGOON 2"], hue: 0.52, pad: "the 3D pad"),
        .init(rank: 5, title: "Guardian Heroes", year: 1996, developer: "Treasure", genre: "Beat ’em up", blurb: "Swords, magic and a very strong skeleton, on three planes deep, with a story that forks wherever you do.", also: ["GUARDIAN HEROES"], hue: 0.10, pad: "two controllers"),
        .init(rank: 6, title: "Sega Rally Championship", year: 1995, developer: "Sega AM3", genre: "Racing", blurb: "Three tracks and two cars, and people are still trying to go a second quicker. Mud feels like mud.", also: ["Sega Rally Championship Plus", "SEGA RALLY"], hue: 0.33, pad: "the 3D pad"),
        .init(rank: 7, title: "Virtua Fighter 2", year: 1995, developer: "Sega AM2", genre: "Fighting", blurb: "High resolution, sixty frames a second, and a lifetime of things to learn. The one everybody had.", also: ["VIRTUA FIGHTER2"], hue: 0.62, pad: "two controllers"),
        .init(rank: 8, title: "Shining Force III", year: 1997, developer: "Camelot", genre: "Strategy", blurb: "A war between two empires, seen from three sides over three games. Only the first left Japan.", also: ["Shining Force III - Scenario 1", "SHINING FORCE 3"], hue: 0.14),
        .init(rank: 9, title: "Dragon Force", year: 1996, developer: "Sega", genre: "Strategy", blurb: "Eight kingdoms, and battles of a hundred against a hundred, all drawn at once.", also: ["Dragon Force - Ryuu Teikoku no Densetsu", "DRAGON FORCE"], hue: 0.99),
        .init(rank: 10, title: "Saturn Bomberman", year: 1996, developer: "Hudson Soft", genre: "Party", blurb: "Ten players on one television, with two multitaps and a big enough sofa. Two’s fine too.", also: ["SATURN BOMBERMAN"], hue: 0.55, pad: "two controllers"),
        .init(rank: 11, title: "Burning Rangers", year: 1998, developer: "Sonic Team", genre: "Action", blurb: "Firefighters of the future, talked through collapsing buildings by a voice in the ear, and lit by fire that glows.", also: ["BURNING RANGERS"], hue: 0.05, pad: "the 3D pad"),
        .init(rank: 12, title: "Fighters Megamix", year: 1996, developer: "Sega AM2", genre: "Fighting", blurb: "Everyone from Virtua Fighter 2 against everyone from Fighting Vipers. And then the car from Daytona.", also: ["FIGHTERS MEGAMIX"], hue: 0.94, pad: "two controllers"),
        .init(rank: 13, title: "X-Men vs. Street Fighter", year: 1997, developer: "Capcom", genre: "Fighting", blurb: "The arcade’s, all of it: tag partners in the middle of a combo, without a pause. It needs the 4 MB cartridge.", also: ["X-MEN VS STREET FIGHTER", "X-Men vs Street Fighter"], hue: 0.72, pad: "two controllers"),
        .init(rank: 14, title: "Dungeons & Dragons Collection", year: 1999, developer: "Capcom", genre: "Beat ’em up", blurb: "Tower of Doom and Shadow over Mystara: a fighter, a cleric, a wizard and a great many kobolds.", also: ["Dungeons and Dragons Collection", "Dungeons & Dragons Collection - Shadow over Mystara", "Dungeons & Dragons Collection - Tower of Doom"], hue: 0.08, pad: "two controllers"),
        .init(rank: 15, title: "Daytona USA: Championship Circuit Edition", year: 1996, developer: "Sega", genre: "Racing", blurb: "Blue, blue skies. The second go at bringing the arcade home, by the people who made Sega Rally fly.", also: ["Daytona USA - Championship Circuit Edition", "Daytona USA CCE", "Daytona USA - Circuit Edition"], hue: 0.60, pad: "the 3D pad"),
        .init(rank: 16, title: "Grandia", year: 1997, developer: "Game Arts", genre: "Role-playing", blurb: "A boy who wants to see what’s over the wall at the end of the world. It’s worth the climb.", also: ["GRANDIA"], hue: 0.38),
        .init(rank: 17, title: "Sakura Wars", year: 1996, developer: "Sega and Red", genre: "Adventure", blurb: "A theatre company by day, and steam-driven armour by night. Half drama, half strategy, and Japan adored it.", also: ["Sakura Taisen", "SAKURA TAISEN"], hue: 0.92),
        .init(rank: 18, title: "The Legend of Oasis", year: 1996, developer: "Ancient", genre: "Action adventure", blurb: "Six spirits to call, out of a drop of water or a shadow on the floor, in the handsomest 2D there was.", also: ["The Story of Thor 2", "Legend of Oasis, The", "Thor - Seireioukiden", "Story of Thor 2, The"], hue: 0.45),
        .init(rank: 19, title: "PowerSlave", year: 1996, developer: "Lobotomy Software", genre: "First-person", blurb: "Ancient Egypt, a machete, and a smoother engine than anyone thought the console had in it. Exhumed in Europe.", also: ["Exhumed", "1999 AD - Resurrection of the Pharaoh", "POWERSLAVE"], hue: 0.11),
        .init(rank: 20, title: "Virtua Cop", year: 1995, developer: "Sega AM2", genre: "Light gun", blurb: "Reload. Three streets of gangsters who fall just where you hit them. The pad can aim too.", also: ["VIRTUA COP"], hue: 0.64, pad: "two controllers"),
        .init(rank: 21, title: "DoDonPachi", year: 1997, developer: "Cave", genre: "Shooter", blurb: "More bullets than there are gaps between them, and a second lap for anyone who asks for it.", also: ["DODONPACHI", "Do Don Pachi"], hue: 0.97, pad: "two controllers"),
        .init(rank: 22, title: "Magic Knight Rayearth", year: 1995, developer: "Sega", genre: "Action role-playing", blurb: "Three schoolgirls, a floating island, and the last game to come out for the console in America.", also: ["Mahou Kishi Rayearth", "MAGIC KNIGHT RAYEARTH"], hue: 0.87),
        .init(rank: 23, title: "Astal", year: 1995, developer: "Sega", genre: "Platform", blurb: "A strong boy, a clever bird, and a forest that seems to be painted as you go through it.", also: ["ASTAL"], hue: 0.30, pad: "two controllers"),
        .init(rank: 24, title: "Clockwork Knight", year: 1994, developer: "Sega", genre: "Platform", blurb: "Toys wage war in the bedroom after midnight, with a theme tune you’ll be humming.", also: ["Clockwork Knight - Pepperouchou's Adventure", "Clockwork Knight - Pepperouchau no Daibouken", "CLOCKWORK KNIGHT"], hue: 0.16),
        .init(rank: 25, title: "DecAthlete", year: 1996, developer: "Sega AM3", genre: "Sports", blurb: "Ten events and three sore thumbs. Athlete Kings in Europe: the shot-putter’s the one to be.", also: ["Athlete Kings", "DECATHLETE"], hue: 0.02, pad: "two controllers"),
    ]
}

/// A program that comes with MacSaturn.
struct Included: Identifiable {
    let file: String, title: String, detail: String, about: String, hue: Double
    var id: String { file }
    var url: URL? { AppSettings.resource("programs/\(file)") }
    static let all: [Included] = [
        .init(file: "Hello.s", title: "Hello", detail: "Demo · SH-2", about: "Stars and dunes on VDP2’s layers, a ship and bouncing balls on VDP1, and a tune. The D-pad flies the ship, and A drops a ball.", hue: 0.09),
        .init(file: "Ringrise.s", title: "Ringrise", detail: "Demo · Both processors", about: "A world with rings and two moons, shaded corner by corner, over a floor that turns. The D-pad goes round it, and B and C lower and higher.", hue: 0.62),
        .init(file: "Ringbreak.s", title: "Ringbreak", detail: "Game · SH-2", about: "Bat and ball that goes round and round. Start to play, left and right to move, and A to let go. A second player can join in with Start.", hue: 0.36),
    ]
}

// The same set as the Mac app's picker.
export const EMOJI: [string, string][] = [
  ["Smileys", "😀😃😄😁😆😅🤣😂🙂🙃😉😊😇🥰😍🤩😘😗😚😙😋😛😜🤪😝🤑🤗🤭🤫🤔🤐🤨😐😑😶🙄😏😣😥😮🤯😪😫🥱😴😌😎🤓🥳🥺😢😭😤😠😡🤬😱😨😰😓🤒🤕🤢🤮🥵🥶😷"],
  ["People", "👋🤚🖐✋🖖👌🤌🤏✌️🤞🤟🤘🤙👈👉👆👇☝️👍👎✊👊🤛🤜👏🙌👐🤲🙏✍️💅💪🦾🧠👀👁👅👄👶🧒👦👧🧑👱👨👩🧔👴👵🙍🙎🙅🙆💁🙋🙇🤦🤷🧑‍💻🧑‍🍳🧑‍🎓"],
  ["Hearts", "❤️🧡💛💚💙💜🖤🤍🤎💔❣️💕💞💓💗💖💘💝💟☮️✨⭐️🌟💫🔥💥💯💢💦💨🎉🎊🎈🎁🏆🥇"],
  ["Nature", "🐶🐱🐭🐹🐰🦊🐻🐼🐨🐯🦁🐮🐷🐸🐵🐔🐧🐦🦆🦉🐴🦄🐝🦋🐢🐍🐙🐠🐬🐳🌵🎄🌲🌳🌴🌱🍀🌿🍁🍂🌸🌹🌻🌞🌙🌈☀️⛅️☁️🌧⚡️❄️🌊"],
  ["Food", "🍏🍎🍊🍋🍌🍉🍇🍓🍒🥭🍍🥥🥝🍅🥑🌽🥕🍞🧀🍳🥞🍔🍟🍕🌭🌮🌯🍝🍜🍣🍤🍩🍪🎂🍰🍫🍬🍭☕️🍵🍺🍷🥂🍹🥤"],
  ["Activity", "⚽️🏀🏈⚾️🎾🏐🏉🏏🏓🏸🥊🎯🎳🎮🎲🎧🎤🎸🎹🥁🎬🎨🏊🚴🧘🎣🏄🏆"],
  ["Travel", "🚗🚕🚙🚌🏎🚓🚑🚒🚲🛵🏍✈️🚀🛸🚁⛵️🚢🏠🏢🏥🏦🏨🏖🏝🏔🗻🌆🌃🌉🎡🎢"],
  ["Objects", "⌚️📱💻⌨️🖥🖨📷🎥📞☎️📺⏰💡🔋🔌💰💳💎🔧🔨🧰🔒🔑📦✉️📝📌📎📚🎓✏️🖊🧹🛒🚪"],
  ["Symbols", "✅❌❓❗️‼️⚠️🚫♻️✔️➕➖➡️⬅️⬆️⬇️🔄🔔🔕🔊🆗🆒🆕🆓💬💭🗯"],
];

/** Splits on grapheme clusters, so flags and joined emoji stay whole. */
export function splitEmoji(s: string): string[] {
  return [...new Intl.Segmenter().segment(s)].map((x) => x.segment).filter((x) => x.trim());
}

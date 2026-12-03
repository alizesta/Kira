/** Navigation metadata. Pages marked preview never fabricate unavailable functionality. */
export const PAGE_REGISTRY=Object.freeze({
 chat:Object.freeze({id:"chat",label:{fa:"گفت‌وگو",en:"Chat"},status:"preview"}),
 memories:Object.freeze({id:"memories",label:{fa:"حافظه",en:"Memories"},status:"preview"}),
 voice:Object.freeze({id:"voice",label:{fa:"صدا",en:"Voice"},status:"preview"}),
 settings:Object.freeze({id:"settings",label:{fa:"تنظیمات",en:"Settings"},status:"preview"}),
});
export function resolvePage(pageId){return PAGE_REGISTRY[pageId]??null;}
